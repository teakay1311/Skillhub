//! Per-root rescan requirements. Historical runs never become an implicit fallback.
use super::{agents::authorized_roots, source_policy::RootIdentity};
use crate::core::error::AppResult;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const RESCAN_META: &str = "scan_rescan_requirements_v1";
pub const WATCHER_META: &str = "watcher_rescan_pending";
pub const RESCAN_EPOCH_META: &str = "scan_rescan_epoch_v1";

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct RescanCheckpoint {
    roots: BTreeSet<(RootIdentity, bool)>,
    epoch: Option<String>,
}

fn configured_roots(conn: &Connection) -> AppResult<BTreeSet<(RootIdentity, bool)>> {
    Ok(authorized_roots(conn, None, true)?
        .iter()
        .map(|r| (RootIdentity::from(r), r.read_only))
        .collect())
}

fn epoch(conn: &Connection) -> AppResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM app_meta WHERE key=?1",
            [RESCAN_EPOCH_META],
            |r| r.get(0),
        )
        .optional()?)
}

/// One SQL statement also works inside the maintenance/scan transaction.
pub(crate) fn remember_unscoped_rescan(conn: &Connection) -> AppResult<()> {
    conn.execute(
        "INSERT INTO app_meta(key,value) VALUES (?1,'1'),('needs_rescan','1'),(?2,?3)
        ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![
            WATCHER_META,
            RESCAN_EPOCH_META,
            uuid::Uuid::new_v4().to_string()
        ],
    )?;
    Ok(())
}

/// Capture legacy unknown provenance before a new outcome can introduce pending/dirty roots.
pub(crate) fn prepare_scan(conn: &Connection) -> AppResult<RescanCheckpoint> {
    let state = current(conn)?;
    let old_flag = conn
        .prepare("SELECT 1 FROM app_meta WHERE key='needs_rescan' AND value='1'")?
        .exists([])?;
    let sticky = conn
        .prepare("SELECT 1 FROM app_meta WHERE key=?1 AND value='1'")?
        .exists([WATCHER_META])?;
    if old_flag && !sticky && state.pending.is_empty() && state.dirty_roots.is_empty() {
        remember_unscoped_rescan(conn)?;
    }
    Ok(RescanCheckpoint {
        roots: configured_roots(conn)?,
        epoch: epoch(conn)?,
    })
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Requirements {
    pub version: u8,
    pub pending: BTreeSet<RootIdentity>,
    #[serde(default)]
    pub dirty_roots: BTreeSet<RootIdentity>,
    processed_invalidations: BTreeSet<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct RootScanOutcome {
    pub run_uuid: String,
    pub requested: Vec<RootIdentity>,
    pub successful: Vec<RootIdentity>,
    pub failed: Vec<RootIdentity>,
    pub cancelled: bool,
}

fn root_outcome(id: &str, status: &str, counts: &str, raw: &str) -> Option<RootScanOutcome> {
    let scope: serde_json::Value = serde_json::from_str(raw).ok()?;
    if status != "cancelled"
        && (status != "completed"
            || super::scanner::validated_scan_cache_version(id, counts, raw).is_none())
    {
        return None;
    }
    if let Ok(outcome) = serde_json::from_value::<RootScanOutcome>(scope["root_outcome"].clone()) {
        if outcome.run_uuid == id
            && outcome
                .successful
                .iter()
                .chain(&outcome.failed)
                .all(|r| outcome.requested.contains(r))
        {
            return Some(outcome);
        }
        return None;
    }
    // Earlier runs already recorded exact roots, but did not persist failed-root requirements.
    let requested: Vec<RootIdentity> =
        serde_json::from_value(scope.get("source_roots")?.clone()).ok()?;
    let ids: Vec<String> = serde_json::from_value(scope["agent_ids"].clone()).unwrap_or_default();
    let requested = requested
        .into_iter()
        .filter(|r| ids.contains(&r.agent_uuid))
        .collect::<Vec<_>>();
    let successful: Vec<RootIdentity> = serde_json::from_value(scope["successful_roots"].clone())
        .ok()
        .unwrap_or_default();
    let has_errors = serde_json::from_str::<serde_json::Value>(counts)
        .ok()
        .and_then(|c| c["errors"].as_array().map(|a| !a.is_empty()))
        .unwrap_or(false);
    if status != "cancelled" && scope.get("successful_roots").is_none() && !has_errors {
        return None;
    }
    let successful = if status == "cancelled" {
        vec![]
    } else {
        successful
            .into_iter()
            .filter(|r| requested.contains(r))
            .collect()
    };
    let failed = if status == "cancelled" || has_errors {
        requested
            .iter()
            .filter(|r| !successful.contains(r))
            .cloned()
            .collect()
    } else {
        vec![]
    };
    Some(RootScanOutcome {
        run_uuid: id.into(),
        requested,
        successful,
        failed,
        cancelled: status == "cancelled",
    })
}

fn roots_from_scope(scope: &serde_json::Value, current: &[RootIdentity]) -> BTreeSet<RootIdentity> {
    if let Some(raw) = scope.get("source_roots") {
        if let Ok(roots) = serde_json::from_value::<Vec<RootIdentity>>(raw.clone()) {
            if roots
                .iter()
                .all(|r| r.root_path.is_absolute() && !r.agent_uuid.is_empty())
            {
                return roots.into_iter().collect();
            }
        }
    }
    // v2 previously saved Agent UUIDs, but not empty roots. Reconstruct that scope,
    // otherwise require verification of current roots without guessing by display name.
    if let (Some(ids), Some(projects)) = (
        scope
            .get("agent_ids")
            .and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok()),
        scope.get("include_projects").and_then(|v| v.as_bool()),
    ) {
        return current
            .iter()
            .filter(|r| ids.contains(&r.agent_uuid) && (projects || r.scope != "Project"))
            .cloned()
            .collect();
    }
    current.iter().cloned().collect()
}

pub(crate) fn current(conn: &Connection) -> AppResult<Requirements> {
    current_without(conn, None)
}

fn current_without(conn: &Connection, excluded: Option<&str>) -> AppResult<Requirements> {
    let root_specs=authorized_roots(conn,None,true)?;
    let roots=root_specs.iter().map(RootIdentity::from).collect::<Vec<_>>();
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key=?1",
            [RESCAN_META],
            |r| r.get(0),
        )
        .optional()?;
    let mut state = match raw {
        None => Requirements {
            version: 1,
            ..Default::default()
        },
        Some(raw) => serde_json::from_str::<Requirements>(&raw)
            .ok()
            .filter(|s| {
                s.version == 1
                    && s.pending
                        .iter()
                        .all(|r| r.root_path.is_absolute() && !r.agent_uuid.is_empty())
            })
            .unwrap_or_else(|| Requirements {
                version: 1,
                pending: roots.iter().cloned().collect(),
                ..Default::default()
            }),
    };
    let mut stmt = conn.prepare(
        "SELECT run_uuid,status,counts_json,scope_json FROM scan_runs
        WHERE status IN ('completed','invalidated','cancelled') ORDER BY started_at,rowid",
    )?;
    let mut runs = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    runs.retain(|r| excluded != Some(r.0.as_str()));
    let mut permission_pending=BTreeSet::new();
    for (index, (id, status, counts, scope)) in runs.iter().enumerate() {
        if let Some(outcome) = root_outcome(id, status, counts, scope) {
            for root in outcome.successful {
                state.dirty_roots.remove(&root);
                permission_pending.remove(&root);
            }
            state.dirty_roots.extend(outcome.failed);
        }
        if status=="completed" {
            permission_pending.extend(super::scanner::changed_permission_roots(id,counts,scope,&root_specs));
        }
        if status == "cancelled" {
            continue;
        }
        if state.processed_invalidations.contains(id) {
            continue;
        }
        if status == "completed"
            && super::scanner::validated_scan_cache_version(id, counts, scope).is_some()
        {
            continue;
        }
        let scope = serde_json::from_str::<serde_json::Value>(scope).unwrap_or_default();
        let mut affected = roots_from_scope(&scope, &roots);
        // A newer, verified run may already have replaced an invalidated historical run.
        for (new_id, new_status, new_counts, new_scope) in runs.iter().skip(index + 1) {
            if new_status != "completed"
                || super::scanner::validated_scan_cache_version(new_id, new_counts, new_scope)
                    .is_none()
            {
                continue;
            }
            if let Ok(scope) = serde_json::from_str::<serde_json::Value>(new_scope) {
                if let Some(ok) = scope
                    .get("successful_roots")
                    .and_then(|v| serde_json::from_value::<Vec<RootIdentity>>(v.clone()).ok())
                {
                    for root in ok {
                        affected.remove(&root);
                    }
                }
            }
        }
        state.pending.extend(affected);
        state.processed_invalidations.insert(id.clone());
    }
    state.pending.extend(permission_pending);
    state.pending.extend(super::source_policy::changed_permission_roots(conn,&root_specs)?);
    // Removed configuration does not authorize historical sources. Installation policy
    // retains their metadata independently until alias removal is actually proven.
    state.pending.retain(|r| roots.contains(r));
    state.dirty_roots.retain(|r| roots.contains(r));
    Ok(state)
}

fn save(conn: &Connection, state: &Requirements) -> AppResult<()> {
    conn.execute("INSERT INTO app_meta(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![RESCAN_META, serde_json::to_string(state)?])?;
    Ok(())
}

pub(crate) fn remember_permission_changes(conn:&Connection)->AppResult<()> {
    let state=current(conn)?;
    if state.pending.is_empty() {return Ok(());}
    let before:Option<String>=conn.query_row("SELECT value FROM app_meta WHERE key=?1",[RESCAN_META],|r|r.get(0)).optional()?;
    if before.as_deref()!=Some(serde_json::to_string(&state)?.as_str()) {save(conn,&state)?;}
    conn.execute("INSERT INTO app_meta(key,value) VALUES('needs_rescan','1') ON CONFLICT(key) DO UPDATE SET value='1' WHERE value!='1'",[])?;
    Ok(())
}

pub(crate) fn remember_invalidations(conn: &Connection) -> AppResult<()> {
    let state = current(conn)?;
    save(conn, &state)?;
    if !state.pending.is_empty() {
        conn.execute("INSERT INTO app_meta(key,value) VALUES ('needs_rescan','1') ON CONFLICT(key) DO UPDATE SET value='1'", [])?;
    }
    Ok(())
}

pub(crate) fn finish_scan(conn: &Connection, outcome: &RootScanOutcome) -> AppResult<()> {
    let mut state = current(conn)?;
    let roots = configured_roots(conn)?;
    let scope: Option<String> = conn
        .query_row(
            "SELECT scope_json FROM scan_runs WHERE run_uuid=?1",
            [&outcome.run_uuid],
            |r| r.get(0),
        )
        .optional()?;
    let checkpoint = scope
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|v| {
            serde_json::from_value::<RescanCheckpoint>(v["rescan_checkpoint"].clone()).ok()
        });
    let current_epoch = epoch(conn)?;
    let full = !outcome.cancelled
        && outcome.failed.is_empty()
        && !roots.is_empty()
        && roots.iter().all(|(r, _)| outcome.successful.contains(r))
        && checkpoint.is_some_and(|c| c.roots == roots && c.epoch == current_epoch);
    for root in &outcome.successful {
        state.pending.remove(root);
    }
    if full {
        conn.execute("DELETE FROM app_meta WHERE key=?1", [WATCHER_META])?;
    }
    let watcher_pending = conn
        .prepare("SELECT 1 FROM app_meta WHERE key=?1 AND value='1'")?
        .exists([WATCHER_META])?;
    save(conn, &state)?;
    conn.execute("INSERT INTO app_meta(key,value) VALUES ('needs_rescan',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [if !state.pending.is_empty() || !state.dirty_roots.is_empty() || watcher_pending { "1" } else { "0" }])?;
    Ok(())
}

pub(crate) fn root_pending(state: &Requirements, root: &super::agents::AgentRootSpec) -> bool {
    state.pending.contains(&RootIdentity::from(root))
}
