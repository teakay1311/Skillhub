//! Root/entry identity survives installation migration, unlinking and configuration removal.
use super::{
    agents::authorized_roots,
    source_policy::{self, RootIdentity, SourceBinding},
};
use crate::core::{
    error::{AppError, AppResult},
    fs_atomic::canonicalize_best_effort,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub const PREFIX: &str = "source_entries_v1:";

#[derive(Clone, Serialize, Deserialize)]
struct RootSources {
    version: u8,
    root: RootIdentity,
    entries: Vec<SourceBinding>,
    last_outcome_run_uuid: Option<String>,
    verified: bool,
    #[serde(default)]
    unresolved_targets: Vec<PathBuf>,
}

fn key(root: &RootIdentity) -> AppResult<String> {
    Ok(format!("{PREFIX}{}", serde_json::to_string(root)?))
}
fn empty(root: RootIdentity) -> RootSources {
    RootSources {
        version: 1,
        root,
        entries: vec![],
        last_outcome_run_uuid: None,
        verified: false,
        unresolved_targets: vec![],
    }
}
fn valid_entry(s: &SourceBinding) -> bool {
    s.root_path.is_absolute()
        && !s.agent_uuid.is_empty()
        && s.entry_path
            .as_ref()
            .is_some_and(|p| p.is_absolute() && p.parent() == Some(s.root_path.as_path()))
}
fn merge(entries: &mut Vec<SourceBinding>, source: SourceBinding) {
    entries.retain(|old| old.entry_path != source.entry_path);
    entries.push(source);
}
fn save(conn: &Connection, record: &RootSources) -> AppResult<()> {
    conn.execute("INSERT INTO app_meta(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key(&record.root)?,serde_json::to_string(record)?])?;
    Ok(())
}

fn view(conn:&Connection)->AppResult<BTreeMap<RootIdentity,RootSources>> {Ok(view_with_policy(conn,false)?.0)}
fn view_with_policy(conn:&Connection,collect_protection:bool)->AppResult<(BTreeMap<RootIdentity,RootSources>,source_policy::SourceProtection)> {
    let mut stored = BTreeMap::new();
    let mut stmt =
        conn.prepare("SELECT key,value FROM app_meta WHERE key GLOB 'source_entries_v1:*'")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (key, raw) = row?;
        let Ok(root) = serde_json::from_str::<RootIdentity>(&key[PREFIX.len()..]) else {
            continue;
        };
        if !root.root_path.is_absolute() || root.agent_uuid.is_empty() {
            continue;
        }
        let record = serde_json::from_str::<RootSources>(&raw).ok().filter(|p| {
            p.version == 1
                && p.root == root
                && p.entries.iter().all(|s| s.root() == root && valid_entry(s))
        });
        stored.insert(root, record);
    }
    let ((sources,unknown),protected)=source_policy::context_evidence(conn,collect_protection)?;
    let mut fallback = BTreeMap::<RootIdentity, RootSources>::new();
    for s in &sources {
        if !valid_entry(s) {
            continue;
        }
        let root = s.root();
        if !stored.get(&root).is_some_and(|p| p.is_some()) {
            let r = fallback.entry(root.clone()).or_insert_with(|| empty(root));
            // known_contexts returns most recent history first; do not overwrite it with old rows.
            if !r.entries.iter().any(|e| e.entry_path == s.entry_path) {
                r.entries.push(s.clone());
            }
        }
    }
    for (root, path) in &unknown {
        if !stored.get(&root).is_some_and(|p| p.is_some()) {
            let r = fallback.entry(root.clone()).or_insert_with(|| empty(root.clone()));
            if !r.unresolved_targets.contains(&path) {
                r.unresolved_targets.push(path.clone());
            }
        }
    }
    if !fallback.is_empty() {
        let mut scans = conn.prepare("SELECT run_uuid,counts_json,scope_json FROM scan_runs WHERE status='completed' ORDER BY started_at,rowid")?;
        for row in scans.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })? {
            let (id, counts, raw) = row?;
            if super::scanner::validated_scan_cache_version(&id, &counts, &raw) != Some(2) {
                continue;
            }
            let scope: serde_json::Value = serde_json::from_str(&raw)?;
            let ids: Vec<String> =
                serde_json::from_value(scope["agent_ids"].clone()).unwrap_or_default();
            let complete: Vec<RootIdentity> =
                serde_json::from_value(scope["successful_roots"].clone()).unwrap_or_default();
            let bindings: Vec<SourceBinding> =
                serde_json::from_value(scope["source_bindings"].clone()).unwrap_or_default();
            for root in complete {
                // Agent deletion filters cache bindings; that is not an empty filesystem scan.
                if !ids.contains(&root.agent_uuid) {
                    continue;
                }
                if let Some(record) = fallback.get_mut(&root) {
                    let current = bindings
                        .iter()
                        .filter(|b| b.root() == root && valid_entry(b))
                        .cloned()
                        .collect::<Vec<_>>();
                    let retained = record
                        .entries
                        .iter()
                        .filter(|s| {
                            !current.iter().any(|b| b.entry_path == s.entry_path)
                                && s.entry_path.as_ref().is_some_and(
                                    |p| match fs::symlink_metadata(p) {
                                        Ok(m) => m.file_type().is_symlink() || s.read_only,
                                        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
                                    },
                                )
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    record.entries = current;
                    record.entries.extend(retained);
                    record.unresolved_targets.clear();
                    record.verified = true;
                    record.last_outcome_run_uuid = Some(id.clone());
                }
            }
        }
    }
    for (root, record) in stored {
        match record {
            Some(record) => {
                fallback.insert(root, record);
            }
            None => {
                let record = fallback.entry(root.clone()).or_insert_with(|| empty(root));
                record.version = 0;
                record.verified = false;
            }
        }
    }
    Ok((fallback,protected))
}

/// Mutating callers invoke this inside their transaction before discarding old context.
pub(crate) fn ensure(conn: &Connection) -> AppResult<()> {
    for record in view(conn)?.into_values() {
        if record.version == 1
            && !conn
                .prepare("SELECT 1 FROM app_meta WHERE key=?1")?
                .exists([key(&record.root)?])?
        {
            save(conn, &record)?;
        }
    }
    Ok(())
}

pub(crate) fn accepts(conn: &Connection, root: &RootIdentity, run: &str) -> AppResult<bool> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key=?1",
            [key(root)?],
            |r| r.get(0),
        )
        .optional()?;
    let prior = raw
        .and_then(|s| serde_json::from_str::<RootSources>(&s).ok())
        .and_then(|p| p.last_outcome_run_uuid);
    let Some(prior) = prior else {
        return Ok(true);
    };
    let order = |id: &str| -> AppResult<Option<(String, i64)>> {
        Ok(conn
            .query_row(
                "SELECT started_at,rowid FROM scan_runs WHERE run_uuid=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    };
    Ok(match (order(run)?, order(&prior)?) {
        (Some(new), Some(old)) => new >= old,
        _ => true,
    })
}

pub(crate) fn apply_scan(
    conn: &Connection,
    run: &str,
    requested: &[RootIdentity],
    successful: &[RootIdentity],
    bindings: &[SourceBinding],
) -> AppResult<()> {
    let mut records = view(conn)?;
    for root in requested {
        if !accepts(conn, root, run)? {
            continue;
        }
        let record = records
            .entry(root.clone())
            .or_insert_with(|| empty(root.clone()));
        if record.version != 1 && !successful.contains(root) {
            continue;
        }
        if successful.contains(root) {
            record.entries.clear();
            record.unresolved_targets.clear();
            record.verified = true;
            record.version = 1;
        } else {
            record.verified = false;
        }
        for binding in bindings
            .iter()
            .filter(|b| b.root() == *root && valid_entry(b))
        {
            merge(&mut record.entries, binding.clone());
        }
        record.last_outcome_run_uuid = Some(run.into());
        save(conn, record)?;
    }
    Ok(())
}

fn entry_protects(source:&SourceBinding,target:&Path,root_protected:bool)->bool {
    protective_targets(source,root_protected).into_iter().flatten().any(|p|p==target)
}
// Resolve live entry metadata once; both mutation guards and projection use this result.
fn protective_targets(source:&SourceBinding,root_protected:bool)->[Option<PathBuf>;2] {
    if !source.is_symlink && !source.read_only && !root_protected {return [None,None];}
    let Some(entry)=&source.entry_path else{return [source.target_path.clone(),None]};
    match fs::symlink_metadata(entry) {
        Ok(m) if source.is_symlink && !m.file_type().is_symlink()=>return [None,None],
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return [None,None],
        Err(_)=>return [source.target_path.clone(),(!source.is_symlink).then(||entry.clone())],
        _=>(),
    }
    match fs::canonicalize(entry) {
        Ok(path)=>[Some(path),None],
        Err(_)=>{
            let current=fs::read_link(entry).ok().map(|p|if p.is_absolute(){p}else{source.root_path.join(p)})
                .map(|p|canonicalize_best_effort(&p));
            [current,source.target_path.clone()]
        }
    }
}

fn root_aliases(root: &Path, target: &Path) -> Option<bool> {
    let entries = match fs::read_dir(root) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(false),
        Err(_) => return None,
    };
    for entry in entries {
        let entry = entry.ok()?;
        if !fs::symlink_metadata(entry.path())
            .ok()?
            .file_type()
            .is_symlink()
        {
            continue;
        }
        if fs::canonicalize(entry.path()).ok().as_deref() == Some(target) {
            return Some(true);
        }
    }
    Some(false)
}

pub(crate) fn mutation_protected(conn: &Connection, target: &Path) -> AppResult<bool> {
    Ok(protection_reason(conn, target)?.is_some())
}

/// Read-only evidence for one projection; grants are never inferred from namespace.
pub(crate) struct ProjectionContext {
    pub namespace: source_policy::ContextIndex,
    protected_paths: std::collections::BTreeSet<PathBuf>,
    uncertain: Vec<RootSources>,
}
impl ProjectionContext {
    pub fn protects(&self,target:&Path)->bool {
        self.protected_paths.contains(target)
            || protection_reason_in(self.uncertain.iter(),target,&self.namespace).is_some()
    }
}
pub(crate) fn projection_context(conn:&Connection,roots:&[super::agents::AgentRootSpec])->AppResult<ProjectionContext> {
    #[cfg(test)] let started=std::time::Instant::now();
    let (records,policy_guards)=view_with_policy(conn,true)?;
    let source_policy::SourceProtection{paths:mut protected_paths,entries}=policy_guards;
    #[cfg(test)] let view_ms=started.elapsed().as_secs_f64()*1000.0;
    let sources=records.values().flat_map(|r|r.entries.iter().cloned()).collect::<Vec<_>>();
    let namespace=source_policy::ContextIndex::with_history(conn,roots,&sources)?;
    for record in records.values() {
        let protected=namespace.root_protected(&record.root);
        for source in record.entries.iter().filter(|s|record.version!=1 || protected || s.read_only || s.is_symlink) {
            // The same entry was already checked against this target in this read phase.
            if let Some((checked,path))=source.entry_path.as_ref().and_then(|p|entries.get(p)) {
                if checked.root()==source.root() && checked.physical_key==source.physical_key
                    && checked.target_path==source.target_path && checked.is_symlink==source.is_symlink {
                    protected_paths.insert(path.clone());continue;
                }
            }
            protected_paths.extend(protective_targets(source,protected || record.version!=1).into_iter().flatten());
        }
    }
    #[cfg(test)] if std::env::var_os("SKILLHUB_R1_PROFILE").is_some() {eprintln!("R1_PHASE view_ms={view_ms} total_ms={} bindings={}",started.elapsed().as_secs_f64()*1000.0,sources.len());}
    Ok(ProjectionContext{namespace,protected_paths,uncertain:records.into_values().filter(|r|r.version!=1 || !r.verified).collect()})
}

pub(crate) fn context_index(conn:&Connection,roots:&[super::agents::AgentRootSpec])->AppResult<source_policy::ContextIndex> {
    source_policy::ContextIndex::with_history(conn,roots,&bindings(conn)?)
}

pub(crate) fn protection_reason(conn: &Connection, target: &Path) -> AppResult<Option<String>> {
    let roots=authorized_roots(conn,None,true)?;let context=context_index(conn,&roots)?;
    protection_reason_with_context(conn,target,&context)
}

pub(crate) fn protection_reason_with_context(conn:&Connection,target:&Path,context:&source_policy::ContextIndex)->AppResult<Option<String>> {
    Ok(protection_reason_in(view(conn)?.values(),target,context))
}
fn protection_reason_in<'a>(records:impl IntoIterator<Item=&'a RootSources>,target:&Path,context:&source_policy::ContextIndex)->Option<String> {
    if target.canonicalize().is_err() && target.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Some("Đường dẫn chứa .. chưa xác minh được. Hãy chọn lại nguồn.".into());
    }
    for record in records {
        if record.version != 1
            && (target.parent() == Some(record.root.root_path.as_path())
                || record.unresolved_targets.iter().any(|p| p == target)
                || record.entries.iter().any(|s| {
                    s.target_path.as_deref() == Some(target)
                        || s.entry_path.as_deref() == Some(target)
                }))
        {
            return Some(format!("Metadata nguồn tại '{}' chưa hợp lệ. Hãy quét lại root này trước khi thay đổi bản cài.",record.root.root_path.display()));
        }
        // Prefer the actual resolved context, including inherited category roots.
        // A removed root retains namespace protection from its historical identity.
        let root_protected=context.root_protected(&record.root);
        if let Some(source) = record.entries.iter().find(|s| entry_protects(s, target,root_protected)) {
            return Some(format!("Bản cài được bảo vệ bởi nguồn chỉ đọc/liên kết '{}'. Hãy kiểm tra nguồn và quét lại root '{}'.",
                source.entry_path.as_deref().unwrap_or(&source.root_path).display(),source.root_path.display()));
        }
        if !record.verified {
            match root_aliases(&record.root.root_path, target) {
                Some(true) => return Some(format!("Root '{}' còn liên kết tới bản cài. Hãy kiểm tra nguồn và quét lại root này.",record.root.root_path.display())),
                None if record.unresolved_targets.iter().any(|p| p == target)
                    || target.parent() == Some(record.root.root_path.as_path()) =>
                {
                    return Some(format!("Chưa xác minh được nguồn tại '{}'. Hãy kiểm tra quyền đọc và quét lại root này.",record.root.root_path.display()))
                }
                _ => (),
            }
        }
    }
    None
}

pub(crate) fn bindings(conn: &Connection) -> AppResult<Vec<SourceBinding>> {
    Ok(view(conn)?.into_values().flat_map(|r| r.entries).collect())
}

pub(crate) fn preserve_policy(
    conn: &Connection,
    sources: &[SourceBinding],
    unknown: &[RootIdentity],
) -> AppResult<()> {
    let mut records = view(conn)?;
    let mut roots = sources
        .iter()
        .map(SourceBinding::root)
        .chain(unknown.iter().cloned())
        .collect::<Vec<_>>();
    roots.sort();
    roots.dedup();
    for root in roots {
        let record = records
            .entry(root.clone())
            .or_insert_with(|| empty(root.clone()));
        if record.version != 1 {
            return Err(AppError::validation("Metadata nguồn chưa xác minh được. Hãy quét lại root liên quan trước khi bỏ policy bản cài."));
        }
        let mut changed = false;
        for source in sources
            .iter()
            .filter(|s| s.root() == root && valid_entry(s))
        {
            if !record
                .entries
                .iter()
                .any(|b| b.entry_path == source.entry_path)
                && source
                    .entry_path
                    .as_ref()
                    .is_some_and(|p| match fs::symlink_metadata(p) {
                        Ok(m) => m.file_type().is_symlink() || source.read_only,
                        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
                    })
            {
                merge(&mut record.entries, source.clone());
                record.verified = false;
                changed = true;
            }
        }
        let exists = conn
            .prepare("SELECT 1 FROM app_meta WHERE key=?1")?
            .exists([key(&root)?])?;
        if changed || !exists {
            save(conn, record)?;
        }
    }
    Ok(())
}

pub(crate) fn migrate_target_hint(conn: &Connection, old: &str, new: &str) -> AppResult<()> {
    for mut record in view(conn)?.into_values().filter(|r| r.version == 1) {
        let mut changed = false;
        for source in &mut record.entries {
            if source.physical_key == old {
                source.physical_key = new.into();
                changed = true;
            }
        }
        if changed {
            save(conn, &record)?;
        }
    }
    Ok(())
}

pub(crate) fn configuration_changed(conn: &Connection, agent: &str, scope: &str) -> AppResult<()> {
    let active = authorized_roots(conn, None, true)?;
    let known = bindings(conn)?;
    let mut stmt = conn.prepare(
        "SELECT physical_key,project_uuid FROM agent_consumers WHERE agent_uuid=?1 AND scope=?2",
    )?;
    let rows = stmt
        .query_map(params![agent, scope], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (key, project) in rows {
        if !known.iter().any(|b| {
            b.physical_key == key
                && b.agent_uuid == agent
                && b.scope == scope
                && b.project_uuid == project
                && active.iter().any(|r| b.matches(r))
                && b.live()
        }) {
            conn.execute("UPDATE agent_consumers SET availability='unknown' WHERE physical_key=?1 AND agent_uuid=?2 AND scope=?3 AND project_uuid IS ?4",params![key,agent,scope,project])?;
        }
    }
    Ok(())
}

/// Only completed roots may detach an alias consumer. Missing direct installs keep their intent.
pub(crate) fn reconcile_consumers(
    conn: &Connection,
    completed: &[RootIdentity],
    previous: &[SourceBinding],
) -> AppResult<()> {
    let active = authorized_roots(conn, None, true)?;
    let current = bindings(conn)?;
    let mut stmt=conn.prepare("SELECT ac.physical_key,ac.agent_uuid,ac.scope,ac.project_uuid,pi.canonical_path FROM agent_consumers ac
        JOIN physical_installations pi ON pi.physical_key=ac.physical_key WHERE pi.presence!='uninstalled'")?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (key, agent, scope, project, path) in rows {
        let matches = |b: &&SourceBinding| {
            b.physical_key == key
                && b.agent_uuid == agent
                && b.scope == scope
                && b.project_uuid == project
        };
        let candidates = active
            .iter()
            .filter(|r| r.agent_uuid == agent && r.scope == scope && r.project_uuid == project)
            .map(RootIdentity::from)
            .collect::<Vec<_>>();
        let prior = previous.iter().filter(matches).collect::<Vec<_>>();
        let touched = candidates.iter().any(|r| completed.contains(r))
            || prior.iter().any(|b| completed.contains(&b.root()));
        if !touched {
            continue;
        }
        let remaining = current.iter().filter(matches).collect::<Vec<_>>();
        if remaining
            .iter()
            .any(|b| active.iter().any(|r| b.matches(r)) && b.live())
        {
            continue;
        }
        // Historical roots retain protection evidence, not active installation authority.
        if candidates.iter().any(|r| !completed.contains(r)) {
            continue;
        }
        let direct = prior.iter().any(|b| !b.is_symlink)
            || candidates
                .iter()
                .any(|r| Path::new(&path).parent() == Some(r.root_path.as_path()));
        let active_direct = prior
            .iter()
            .any(|b| !b.is_symlink && active.iter().any(|r| b.matches(r)))
            || candidates
                .iter()
                .any(|r| Path::new(&path).parent() == Some(r.root_path.as_path()));
        if direct && active_direct {
            continue;
        }
        let alias = prior.iter().any(|b| b.is_symlink);
        let alias = if alias {
            true
        } else {
            let mut history=conn.prepare("SELECT source_json FROM observations WHERE physical_key=?1 AND source_json IS NOT NULL")?;
            let mut found = false;
            let mut historical_direct = false;
            for raw in history.query_map([&key], |r| r.get::<_, String>(0))? {
                if let Ok(old) = serde_json::from_str::<Vec<SourceBinding>>(&raw?) {
                    for b in old.iter().filter(|b| {
                        b.agent_uuid == agent && b.scope == scope && b.project_uuid == project
                    }) {
                        found |= b.is_symlink;
                        historical_direct |= !b.is_symlink;
                    }
                }
            }
            found && !historical_direct
        };
        if alias && !direct {
            conn.execute("DELETE FROM agent_consumers WHERE physical_key=?1 AND agent_uuid=?2 AND scope=?3 AND project_uuid IS ?4",params![key,agent,scope,project])?;
        } else {
            conn.execute("UPDATE agent_consumers SET availability='unknown' WHERE physical_key=?1 AND agent_uuid=?2 AND scope=?3 AND project_uuid IS ?4",params![key,agent,scope,project])?;
        }
    }
    Ok(())
}

pub(crate) fn remove_entry(conn:&Connection,path:&Path)->AppResult<()> {
    for mut record in view(conn)?.into_values().filter(|r|r.version==1) {
        record.entries.retain(|s|s.entry_path.as_deref()!=Some(path));save(conn,&record)?;
    } Ok(())
}

/// Permission migration needs stored flags only, not the live/fallback registry view.
pub(crate) fn changed_permission_roots(conn:&Connection,roots:&[super::agents::AgentRootSpec])->AppResult<std::collections::BTreeSet<RootIdentity>> {
    let configured:BTreeMap<_,_>=roots.iter().map(|r|(RootIdentity::from(r),r.read_only)).collect();
    let mut changed=std::collections::BTreeSet::new();
    let mut stmt=conn.prepare("SELECT value FROM app_meta WHERE key GLOB 'source_entries_v1:*'")?;
    for raw in stmt.query_map([],|r|r.get::<_,String>(0))? {
        if let Ok(record)=serde_json::from_str::<RootSources>(&raw?) {
            if record.version==1 && record.entries.iter().any(|s|configured.get(&s.root()).is_some_and(|read_only|*read_only!=s.read_only)) {changed.insert(record.root);}
        }
    }
    Ok(changed)
}
