use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use crate::core::cas::InspectedPackage;
use crate::core::db::Database;
use crate::core::error::{AppError, AppResult};
use crate::core::models::{
    EditorDraftDto, FilePreviewDto, FileTreeEntryDto, GroupDto, SkillDto, SkillSource,
    MAX_BATCH_SKILLS, UNGROUPED_NAME, UNGROUPED_UUID,
};
use crate::core::validation::{
    normalize_key, parse_and_validate_skill_md, validate_description_override,
    validate_display_name, validate_short_entity_name,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum EditorCommitResult {
    Saved {
        skill: SkillDto,
    },
    Unchanged {
        skill: SkillDto,
    },
    Conflict {
        reason: String,
        original_state: String, // active_modified | trash | purged
        base_hash: String,
        current_hash: Option<String>,
        has_base_package: bool,
    },
}

pub fn store_package_metadata_tx(
    conn: &rusqlite::Connection,
    inspected: &InspectedPackage,
) -> AppResult<()> {
    let manifest_json = serde_json::to_string(&inspected.manifest)?;
    let safety_status = if inspected.safety_reasons.is_empty() {
        "clean"
    } else {
        "sensitive"
    };
    let safety_reasons_json = serde_json::to_string(&inspected.safety_reasons)?;
    let validation_status = if inspected.validation_error.is_none() {
        "valid"
    } else {
        "invalid"
    };
    let slug = inspected
        .parsed
        .as_ref()
        .map(|p| p.name.clone())
        .unwrap_or_default();
    let yaml_desc = inspected
        .parsed
        .as_ref()
        .map(|p| p.description.clone())
        .unwrap_or_default();

    conn.execute(
        "INSERT INTO packages (package_hash, total_bytes, file_count, manifest_json, skill_md_text, slug, yaml_description, validation_status, safety_status, safety_reasons_json, created_at, unreferenced_since)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL)
         ON CONFLICT(package_hash) DO UPDATE SET unreferenced_since = NULL",
        params![
            inspected.package_hash,
            inspected.total_bytes as i64,
            inspected.file_count as i64,
            manifest_json,
            inspected.skill_md_text,
            slug,
            yaml_desc,
            validation_status,
            safety_status,
            safety_reasons_json,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

pub fn list_groups(db: &Database) -> AppResult<Vec<GroupDto>> {
    let conn = db.conn.lock().unwrap();
    let mut stmt = conn.prepare(
        "SELECT g.group_uuid, g.name, g.sort_order, g.is_system, g.revision,
                (SELECT COUNT(*) FROM skills s WHERE s.group_uuid = g.group_uuid AND s.state = 'active') as cnt
         FROM groups g
         WHERE g.deleted_at IS NULL
         ORDER BY g.is_system ASC, g.sort_order ASC, g.name COLLATE NOCASE ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(GroupDto {
                group_uuid: r.get(0)?,
                name: r.get(1)?,
                sort_order: r.get(2)?,
                is_system: r.get::<_, i64>(3)? != 0,
                revision: r.get(4)?,
                count: r.get::<_, i64>(5)? as usize,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn check_group_snapshot(
    conn: &rusqlite::Connection, id: &str, name: &str, revision: i64,
) -> AppResult<()> {
    let current: Option<(String, i64, bool)> = conn.query_row(
        "SELECT name, revision, is_system FROM groups WHERE group_uuid=?1 AND deleted_at IS NULL",
        [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).optional()?;
    match current {
        None => Err(AppError::not_found("Nhóm không còn tồn tại.")),
        Some((_, _, true)) => Err(AppError::validation("Không thể thay đổi nhóm hệ thống.")),
        Some((n, rev, _)) if n == name && rev == revision => Ok(()),
        _ => Err(AppError::revision_mismatch("Nhóm đã thay đổi. Vui lòng mở lại Quản lý nhóm.")),
    }
}

pub fn save_group(
    db: &Database,
    group_uuid: Option<&str>,
    raw_name: &str,
    expected_revision: Option<i64>,
    expected_name: Option<&str>,
) -> AppResult<GroupDto> {
    let clean = validate_short_entity_name(raw_name, "Tên nhóm")?;
    let norm = normalize_key(&clean);
    if norm == normalize_key("Tất cả") || norm == normalize_key(UNGROUPED_NAME) {
        return Err(AppError::validation_field(
            "group",
            "Tên nhóm trùng với nhóm hệ thống.",
        ));
    }

    let now = Utc::now().to_rfc3339();
    let mut guard = db.conn.lock().unwrap();
    let conn = guard.transaction()?;
    if let Some(id) = group_uuid {
        let (Some(name), Some(revision)) = (expected_name, expected_revision) else {
            return Err(AppError::revision_mismatch("Thiếu thông tin nhóm. Vui lòng mở lại."));
        };
        check_group_snapshot(&conn, id, name, revision)?;
    }

    // Check normalized uniqueness (AC66)
    let dup: Option<String> = conn
        .query_row(
            "SELECT group_uuid FROM groups WHERE normalized_name = ?1 AND deleted_at IS NULL",
            params![norm],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(existing_id) = dup {
        if group_uuid != Some(existing_id.as_str()) {
            return Err(AppError::validation_field(
                "group",
                "Tên nhóm đã tồn tại.",
            ));
        }
    }

    let id = match group_uuid {
        Some(existing) => {
            if existing == UNGROUPED_UUID {
                return Err(AppError::validation("Không thể đổi tên nhóm hệ thống."));
            }
            conn.execute(
                "UPDATE groups SET name = ?1, normalized_name = ?2, revision = revision + 1, updated_at = ?3
                 WHERE group_uuid = ?4",
                params![clean, norm, now, existing],
            )?;
            existing.to_string()
        }
        None => {
            let new_id = uuid::Uuid::new_v4().to_string();
            let max_order: i64 = conn.query_row(
                "SELECT COALESCE(MAX(sort_order), 0) FROM groups WHERE is_system = 0 AND deleted_at IS NULL",
                [],
                |r| r.get(0),
            )?;
            conn.execute(
                "INSERT INTO groups (group_uuid, name, normalized_name, sort_order, is_system, revision, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 0, 1, ?5)",
                params![new_id, clean, norm, max_order + 1, now],
            )?;
            new_id
        }
    };

    conn.commit()?;
    drop(guard);
    list_groups(db)?
        .into_iter()
        .find(|g| g.group_uuid == id)
        .ok_or_else(|| AppError::internal("Không thể đọc lại nhóm vừa lưu."))
}

pub fn delete_group(db: &Database, group_uuid: &str, expected_name: &str, expected_revision: i64) -> AppResult<()> {
    if group_uuid == UNGROUPED_UUID {
        return Err(AppError::validation("Không thể xóa nhóm hệ thống."));
    }
    let now = Utc::now().to_rfc3339();
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;

    check_group_snapshot(&tx, group_uuid, expected_name, expected_revision)?;

    // Move both active and trash skills of this group to UNGROUPED_UUID (§4.2)
    tx.execute(
        "UPDATE skills SET group_uuid = ?1, revision = revision + 1, updated_at = ?2
         WHERE group_uuid = ?3 AND state IN ('active','trash')",
        params![UNGROUPED_UUID, now, group_uuid],
    )?;
    tx.execute(
        "UPDATE groups SET deleted_at = ?1, revision = revision + 1, updated_at = ?1
         WHERE group_uuid = ?2",
        params![now, group_uuid],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn fetch_skills_by_state(db: &Database, state: &str) -> AppResult<Vec<SkillDto>> {
    let conn = db.conn.lock().unwrap();
    let mut stmt = conn.prepare(
        "SELECT s.skill_uuid, s.display_name, s.description_override, s.group_uuid,
                COALESCE(g.name, ?1), s.slug, COALESCE(s.package_hash, ''),
                COALESCE(p.total_bytes, 0), COALESCE(p.file_count, 0),
                COALESCE(p.manifest_json, '{\"version\":1,\"entries\":[]}'),
                COALESCE(p.skill_md_text, ''), COALESCE(p.yaml_description, ''),
                s.source_json, s.revision, s.state, COALESCE(p.safety_status, 'clean'),
                s.created_at, s.updated_at
         FROM skills s
         LEFT JOIN groups g ON g.group_uuid = s.group_uuid
         LEFT JOIN packages p ON p.package_hash = s.package_hash
         WHERE s.state = ?2
         ORDER BY s.display_name COLLATE NOCASE ASC, s.skill_uuid ASC",
    )?;

    let raw_rows: Vec<_> = stmt
        .query_map(params![UNGROUPED_NAME, state], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)? as u64,
                r.get::<_, i64>(8)? as usize,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, Option<String>>(12)?,
                r.get::<_, i64>(13)?,
                r.get::<_, String>(14)?,
                r.get::<_, String>(15)?,
                r.get::<_, String>(16)?,
                r.get::<_, String>(17)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    // Aggregate verified physical installations & distinct agent consumers per skill (§16.3)
    let mut inst_stmt = conn.prepare(
        "SELECT pi.owner_skill_uuid, a.display_name, pi.presence, pi.integrity, ac.availability
         FROM physical_installations pi
         JOIN agent_consumers ac ON ac.physical_key = pi.physical_key
         JOIN agents a ON a.agent_uuid = ac.agent_uuid
         WHERE pi.owner_skill_uuid IS NOT NULL AND pi.presence IN ('present','unknown')",
    )?;
    let mut agents_by_skill: BTreeMap<String, HashSet<String>> = BTreeMap::new();
    let mut status_by_skill: BTreeMap<String, String> = BTreeMap::new();

    let inst_iter = inst_stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;

    for row in inst_iter {
        let (suuid, aname, presence, integrity, availability) = row?;
        if presence == "present" && availability != "unknown" {
            agents_by_skill.entry(suuid.clone()).or_default().insert(aname);
        }
        let cur = status_by_skill.entry(suuid).or_insert_with(|| "ok".into());
        if availability == "unknown" || integrity == "modified" {
            *cur = "conflict".into();
        } else if integrity == "old" && *cur != "conflict" {
            *cur = "update".into();
        }
    }
    drop(inst_stmt);

    let mut out = Vec::with_capacity(raw_rows.len());
    for (
        skill_uuid,
        display_name,
        description_override,
        group_uuid,
        group_name,
        slug,
        package_hash,
        byte_size,
        file_count,
        manifest_json,
        skill_md,
        yaml_desc,
        source_json,
        revision,
        st,
        safety_status,
        created_at,
        updated_at,
    ) in raw_rows
    {
        let description = description_override
            .clone()
            .filter(|x| !x.is_empty())
            .unwrap_or(yaml_desc);
        let files: Vec<String> = serde_json::from_str::<crate::core::models::PackageManifest>(&manifest_json)
            .map(|m| m.entries.into_iter().map(|e| e.path).collect())
            .unwrap_or_default();
        let source: Option<SkillSource> = source_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok());
        let mut installed_agents: Vec<String> = agents_by_skill
            .remove(&skill_uuid)
            .map(|set| set.into_iter().collect())
            .unwrap_or_default();
        installed_agents.sort();
        let status = status_by_skill
            .remove(&skill_uuid)
            .unwrap_or_else(|| "ok".into());

        out.push(SkillDto {
            skill_uuid,
            display_name,
            description,
            description_override,
            group_uuid,
            group_name,
            slug,
            package_hash,
            byte_size,
            file_count,
            files,
            skill_md,
            source,
            revision,
            state: st,
            installed_agents,
            status,
            safety_status,
            created_at,
            updated_at,
        });
    }
    Ok(out)
}

/// Batch-fetches SkillDto rows for a specific list of `skill_uuid`s in a single indexed SQL query per chunk
/// (eliminating both FTS5 N+1 queries and `get_skill_by_uuid` full-table scans — Medium #2b).
pub fn fetch_skills_by_uuids(
    db: &Database,
    uuids: &[String],
    state_filter: Option<&str>,
) -> AppResult<Vec<SkillDto>> {
    fetch_skills_by_uuids_conn(&db.conn.lock().unwrap(), uuids, state_filter)
}

fn fetch_skills_by_uuids_conn(conn: &rusqlite::Connection, uuids: &[String], state_filter: Option<&str>) -> AppResult<Vec<SkillDto>> {
    if uuids.is_empty() { return Ok(Vec::new()); }
    let mut out = Vec::with_capacity(uuids.len());

    for chunk in uuids.chunks(500) {
        let placeholders = (0..chunk.len())
            .map(|i| format!("?{}", i + 2))
            .collect::<Vec<_>>()
            .join(", ");
        let state_clause = if state_filter.is_some() {
            format!(" AND s.state = ?{}", chunk.len() + 2)
        } else {
            " AND s.state IN ('active','trash')".to_string()
        };
        let sql = format!(
            "SELECT s.skill_uuid, s.display_name, s.description_override, s.group_uuid,
                    COALESCE(g.name, ?1), s.slug, COALESCE(s.package_hash, ''),
                    COALESCE(p.total_bytes, 0), COALESCE(p.file_count, 0),
                    COALESCE(p.manifest_json, '{{\"version\":1,\"entries\":[]}}'),
                    COALESCE(p.skill_md_text, ''), COALESCE(p.yaml_description, ''),
                    s.source_json, s.revision, s.state, COALESCE(p.safety_status, 'clean'),
                    s.created_at, s.updated_at
             FROM skills s
             LEFT JOIN groups g ON g.group_uuid = s.group_uuid
             LEFT JOIN packages p ON p.package_hash = s.package_hash
             WHERE s.skill_uuid IN ({}){}
             ORDER BY s.display_name COLLATE NOCASE ASC, s.skill_uuid ASC",
            placeholders, state_clause
        );

        let mut dyn_params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(chunk.len() + 2);
        let ungrouped = UNGROUPED_NAME;
        dyn_params.push(&ungrouped);
        for uid in chunk {
            dyn_params.push(uid);
        }
        let st_owned = state_filter.map(String::from);
        if let Some(ref st) = st_owned {
            dyn_params.push(st);
        }

        let mut stmt = conn.prepare(&sql)?;
        let raw_rows: Vec<_> = stmt
            .query_map(rusqlite::params_from_iter(dyn_params.iter().copied()), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)? as u64,
                    r.get::<_, i64>(8)? as usize,
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, Option<String>>(12)?,
                    r.get::<_, i64>(13)?,
                    r.get::<_, String>(14)?,
                    r.get::<_, String>(15)?,
                    r.get::<_, String>(16)?,
                    r.get::<_, String>(17)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        if raw_rows.is_empty() {
            continue;
        }

        // Aggregate installations ONLY for the matched chunk UUIDs
        let inst_ph = (0..chunk.len())
            .map(|i| format!("?{}", i + 1))
            .collect::<Vec<_>>()
            .join(", ");
        let inst_sql = format!(
            "SELECT pi.owner_skill_uuid, a.display_name, pi.presence, pi.integrity, ac.availability
             FROM physical_installations pi
             JOIN agent_consumers ac ON ac.physical_key = pi.physical_key
             JOIN agents a ON a.agent_uuid = ac.agent_uuid
             WHERE pi.owner_skill_uuid IN ({}) AND pi.presence IN ('present','unknown')",
            inst_ph
        );
        let mut inst_stmt = conn.prepare(&inst_sql)?;
        let mut agents_by_skill: BTreeMap<String, HashSet<String>> = BTreeMap::new();
        let mut status_by_skill: BTreeMap<String, String> = BTreeMap::new();
        let inst_iter = inst_stmt.query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        for row in inst_iter {
            let (suuid, aname, presence, integrity, availability) = row?;
            if presence == "present" && availability != "unknown" {
                agents_by_skill.entry(suuid.clone()).or_default().insert(aname);
            }
            let cur = status_by_skill.entry(suuid).or_insert_with(|| "ok".into());
            if availability == "unknown" || integrity == "modified" {
                *cur = "conflict".into();
            } else if integrity == "old" && *cur != "conflict" {
                *cur = "update".into();
            }
        }
        drop(inst_stmt);

        for (
            skill_uuid,
            display_name,
            description_override,
            group_uuid,
            group_name,
            slug,
            package_hash,
            byte_size,
            file_count,
            manifest_json,
            skill_md,
            yaml_desc,
            source_json,
            revision,
            st,
            safety_status,
            created_at,
            updated_at,
        ) in raw_rows
        {
            let description = description_override
                .clone()
                .filter(|x| !x.is_empty())
                .unwrap_or(yaml_desc);
            let files: Vec<String> =
                serde_json::from_str::<crate::core::models::PackageManifest>(&manifest_json)
                    .map(|m| m.entries.into_iter().map(|e| e.path).collect())
                    .unwrap_or_default();
            let source: Option<SkillSource> = source_json
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok());
            let mut installed_agents: Vec<String> = agents_by_skill
                .remove(&skill_uuid)
                .map(|set| set.into_iter().collect())
                .unwrap_or_default();
            installed_agents.sort();
            let status = status_by_skill
                .remove(&skill_uuid)
                .unwrap_or_else(|| "ok".into());

            out.push(SkillDto {
                skill_uuid,
                display_name,
                description,
                description_override,
                group_uuid,
                group_name,
                slug,
                package_hash,
                byte_size,
                file_count,
                files,
                skill_md,
                source,
                revision,
                state: st,
                installed_agents,
                status,
                safety_status,
                created_at,
                updated_at,
            });
        }
    }
    Ok(out)
}

fn build_fts5_match_expr(raw_query: &str) -> Option<String> {
    let tokens: Vec<String> = raw_query
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-'))
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{}\"*", w.replace('"', "")))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" AND "))
    }
}

pub fn list_skills_filtered(
    db: &Database,
    group_uuid: Option<&str>,
    query: &str,
    filter: &str,
    sort: &str,
) -> AppResult<Vec<SkillDto>> {
    let q_norm = normalize_key(query);

    // Fast path: when query is provided, use SQLite FTS5 MATCH index first instead of loading all skills into RAM (§19)
    let mut all = if !q_norm.is_empty() {
        if let Some(fts_expr) = build_fts5_match_expr(query) {
            let matched_uuids: Vec<String> = {
                let conn = db.conn.lock().unwrap();
                let res = conn.prepare(
                    "SELECT s.skill_uuid FROM skills_fts f
                     JOIN skills s ON s.skill_uuid = f.skill_uuid
                     WHERE s.state = 'active' AND skills_fts MATCH ?1",
                );
                match res {
                    Ok(mut stmt) => stmt
                        .query_map(params![fts_expr], |r| r.get::<_, String>(0))
                        .map(|rows| rows.filter_map(Result::ok).collect())
                        .unwrap_or_default(),
                    Err(_) => Vec::new(),
                }
            };
            if !matched_uuids.is_empty() {
                fetch_skills_by_uuids(db, &matched_uuids, Some("active"))?
            } else {
                // Fallback NFC substring check (handles punctuation / partial mid-word substring matches)
                let mut fallback = fetch_skills_by_state(db, "active")?;
                fallback.retain(|s| {
                    normalize_key(&format!("{} {} {}", s.display_name, s.description, s.skill_md))
                        .contains(&q_norm)
                });
                fallback
            }
        } else {
            let mut fallback = fetch_skills_by_state(db, "active")?;
            fallback.retain(|s| {
                normalize_key(&format!("{} {} {}", s.display_name, s.description, s.skill_md))
                    .contains(&q_norm)
            });
            fallback
        }
    } else {
        fetch_skills_by_state(db, "active")?
    };

    // Check unknown-only installations so we never misclassify them as 'none' (§16.3)
    let unknown_only: HashSet<String> = {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT DISTINCT pi.owner_skill_uuid FROM physical_installations pi LEFT JOIN agent_consumers ac USING(physical_key)
             WHERE pi.owner_skill_uuid IS NOT NULL AND (pi.presence = 'unknown' OR ac.availability='unknown')",
        )?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(Result::ok)
            .collect();
        rows
    };

    if let Some(gid) = group_uuid {
        if !gid.is_empty() && gid != "ALL" && gid != "Tất cả" {
            all.retain(|s| s.group_uuid == gid);
        }
    }

    match filter {
        "installed" => all.retain(|s| !s.installed_agents.is_empty()),
        "none" => all.retain(|s| s.installed_agents.is_empty() && !unknown_only.contains(&s.skill_uuid)),
        "issues" => all.retain(|s| s.status != "ok"),
        _ => {}
    }

    all.sort_by(|a, b| {
        let ord = normalize_key(&a.display_name)
            .cmp(&normalize_key(&b.display_name))
            .then_with(|| a.skill_uuid.cmp(&b.skill_uuid));
        if sort == "desc" {
            ord.reverse()
        } else {
            ord
        }
    });

    Ok(all)
}

pub fn get_skill_by_uuid(db: &Database, skill_uuid: &str) -> AppResult<SkillDto> {
    fetch_skills_by_uuids(db, &[skill_uuid.to_string()], None)?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::not_found("Không tìm thấy Skill trong thư viện."))
}

pub fn update_skill_metadata(
    db: &Database,
    skill_uuid: &str,
    raw_name: &str,
    raw_desc_override: &str,
    group_uuid: &str,
    expected_revision: Option<i64>,
) -> AppResult<SkillDto> {
    let name = validate_display_name(raw_name)?;
    let desc_override = validate_description_override(raw_desc_override)?;
    let now = Utc::now().to_rfc3339();

    let mut guard = db.conn.lock().unwrap();
    let conn = guard.transaction()?;
    let (cur_rev, state, skill_md, yaml_desc): (i64, String, String, String) = conn
        .query_row(
            "SELECT s.revision, s.state, COALESCE(p.skill_md_text,''), COALESCE(p.yaml_description,'')
             FROM skills s LEFT JOIN packages p ON p.package_hash = s.package_hash
             WHERE s.skill_uuid = ?1",
            params![skill_uuid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("Skill không còn tồn tại."))?;

    if state != "active" {
        return Err(AppError::validation("Không thể chỉnh sửa Skill đang ở thùng rác."));
    }
    if let Some(exp) = expected_revision {
        if exp != cur_rev {
            return Err(AppError::revision_mismatch(
                "Thông tin Skill đã thay đổi. Vui lòng tải lại trước khi lưu.",
            ));
        }
    }

    let grp_ok: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM groups WHERE group_uuid = ?1 AND deleted_at IS NULL)",
            params![group_uuid],
            |r| r.get::<_, i64>(0),
        )
        .map(|v| v != 0)?;
    if !grp_ok {
        return Err(AppError::validation("Nhóm đích không còn tồn tại."));
    }

    // Metadata update NEVER alters package_hash or marks installations as needing update (AC12)
    conn.execute(
        "UPDATE skills SET display_name = ?1, description_override = ?2, group_uuid = ?3,
                           revision = revision + 1, updated_at = ?4
         WHERE skill_uuid = ?5",
        params![name, desc_override, group_uuid, now, skill_uuid],
    )?;

    let effective_desc = desc_override.as_deref().unwrap_or(&yaml_desc);
    Database::upsert_skill_fts(&conn, skill_uuid, &name, effective_desc, &skill_md, true)?;
    conn.commit()?;
    drop(guard);

    get_skill_by_uuid(db, skill_uuid)
}

pub fn move_skills_group(db: &Database, skill_uuids: &[String], group_uuid: &str) -> AppResult<usize> {
    if skill_uuids.len() > MAX_BATCH_SKILLS {
        return Err(AppError::validation(format!(
            "Mỗi lần chỉ di chuyển tối đa {} Skill.",
            MAX_BATCH_SKILLS
        )));
    }
    let now = Utc::now().to_rfc3339();
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;

    let grp_ok: i64 = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM groups WHERE group_uuid = ?1 AND deleted_at IS NULL)",
        params![group_uuid],
        |r| r.get(0),
    )?;
    if grp_ok == 0 {
        return Err(AppError::validation("Nhóm đích không tồn tại."));
    }

    if skill_uuids.is_empty() || skill_uuids.iter().collect::<HashSet<_>>().len() != skill_uuids.len() {
        return Err(AppError::validation("Danh sách Skill không hợp lệ."));
    }
    let mut moved = 0;
    for id in skill_uuids {
        let changed = tx.execute(
            "UPDATE skills SET group_uuid = ?1, revision = revision + 1, updated_at = ?2
             WHERE skill_uuid = ?3 AND state = 'active'",
            params![group_uuid, now, id],
        )?;
        if changed != 1 {
            return Err(AppError::revision_mismatch("Danh sách Skill đã thay đổi. Vui lòng chọn lại."));
        }
        moved += changed;
    }
    tx.commit()?;
    Ok(moved)
}

pub fn delete_skills_to_trash(db: &Database, skill_uuids: &[String]) -> AppResult<usize> {
    if skill_uuids.len() > MAX_BATCH_SKILLS {
        return Err(AppError::validation(format!(
            "Mỗi lần chỉ xóa tối đa {} Skill.",
            MAX_BATCH_SKILLS
        )));
    }
    let now = Utc::now().to_rfc3339();
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;
    let mut count = 0;
    for id in skill_uuids {
        let changed = tx.execute(
            "UPDATE skills SET state = 'trash', deleted_at = ?1, revision = revision + 1, updated_at = ?1
             WHERE skill_uuid = ?2 AND state = 'active'",
            params![now, id],
        )?;
        if changed > 0 {
            Database::upsert_skill_fts(&tx, id, "", "", "", false)?;
            count += 1;
        }
    }
    tx.commit()?;
    Ok(count)
}

pub fn restore_from_trash(db: &Database, skill_uuid: &str) -> AppResult<SkillDto> {
    let now = Utc::now().to_rfc3339();
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;

    let (display_name, desc_override, group_uuid, pkg_hash, skill_md, yaml_desc): (
        String,
        Option<String>,
        String,
        Option<String>,
        String,
        String,
    ) = tx
        .query_row(
            "SELECT s.display_name, s.description_override, s.group_uuid, s.package_hash,
                    COALESCE(p.skill_md_text,''), COALESCE(p.yaml_description,'')
             FROM skills s LEFT JOIN packages p ON p.package_hash = s.package_hash
             WHERE s.skill_uuid = ?1 AND s.state = 'trash'",
            params![skill_uuid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("Không tìm thấy Skill trong thùng rác."))?;

    let target_group = {
        let ok: i64 = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM groups WHERE group_uuid = ?1 AND deleted_at IS NULL)",
            params![group_uuid],
            |r| r.get(0),
        )?;
        if ok != 0 {
            group_uuid
        } else {
            UNGROUPED_UUID.to_string()
        }
    };

    tx.execute(
        "UPDATE skills SET state = 'active', group_uuid = ?1, deleted_at = NULL,
                           revision = revision + 1, updated_at = ?2
         WHERE skill_uuid = ?3",
        params![target_group, now, skill_uuid],
    )?;

    // Reconcile any physical installations matching this hash/owner
    if let Some(hash) = &pkg_hash {
        tx.execute(
            "UPDATE physical_installations
             SET integrity = CASE WHEN observed_hash = ?1 THEN 'same' WHEN integrity IN ('same','old') THEN 'old' ELSE integrity END
             WHERE owner_skill_uuid = ?2",
            params![hash, skill_uuid],
        )?;
    }

    let eff_desc = desc_override.as_deref().unwrap_or(&yaml_desc);
    Database::upsert_skill_fts(&tx, skill_uuid, &display_name, eff_desc, &skill_md, true)?;
    tx.commit()?;
    drop(conn);

    get_skill_by_uuid(db, skill_uuid)
}

/// Purge permanently (§22.3, AC30, AC112):
/// Sets owner_skill_uuid = NULL on physical_installations while preserving physical_key, dev_ino,
/// observed_hash, ownership, owner_snapshot_name, and agent_consumers so orphan installs remain manageable.
pub fn purge_from_trash(db: &Database, skill_uuid: &str) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;

    let display_name: Option<String> = tx
        .query_row(
            "SELECT display_name FROM skills WHERE skill_uuid = ?1 AND state = 'trash'",
            params![skill_uuid],
            |r| r.get(0),
        )
        .optional()?;
    let Some(name) = display_name else {
        return Err(AppError::not_found("Skill không có trong thùng rác."));
    };

    // Preserve snapshot name & ownership on physical installations, detach active owner
    tx.execute(
        "UPDATE physical_installations
         SET owner_snapshot_name = CASE WHEN owner_snapshot_name = '' THEN ?1 ELSE owner_snapshot_name END,
             owner_skill_uuid = NULL
         WHERE owner_skill_uuid = ?2",
        params![name, skill_uuid],
    )?;

    // Keep tombstone row with state = 'purged' so cloud sync never resurrects it (§17.3)
    tx.execute(
        "UPDATE skills SET state = 'purged', package_hash = NULL, revision = revision + 1, updated_at = ?1, deleted_at = ?1
         WHERE skill_uuid = ?2",
        params![now, skill_uuid],
    )?;
    Database::upsert_skill_fts(&tx, skill_uuid, "", "", "", false)?;
    tx.commit()?;
    drop(conn);

    let _ = db.gc_unreferenced_packages();
    Ok(())
}

/// Editor Draft Recovery (§22.1, AC101-AC105)
pub fn editor_open(db: &Database, skill_uuid: &str) -> AppResult<EditorDraftDto> {
    let workspace = db
        .get_meta("workspace_uuid")?
        .unwrap_or_else(|| "default".into());
    let conn = db.conn.lock().unwrap();

    // If a crash recovery draft already exists, resume it without overwriting (AC105)
    let existing: Option<EditorDraftDto> = conn
        .query_row(
            "SELECT skill_uuid, base_hash, base_revision, draft_text, dirty, updated_at
             FROM editor_drafts WHERE workspace_uuid = ?1 AND skill_uuid = ?2",
            params![workspace, skill_uuid],
            |r| {
                Ok(EditorDraftDto {
                    skill_uuid: r.get(0)?,
                    base_hash: r.get(1)?,
                    base_revision: r.get(2)?,
                    draft_text: r.get(3)?,
                    dirty: r.get::<_, i64>(4)? != 0,
                    updated_at: r.get(5)?,
                })
            },
        )
        .optional()?;
    if let Some(d) = existing.filter(|d| d.dirty) {
        return Ok(d);
    }

    let (base_hash, base_rev, skill_md): (String, i64, String) = conn
        .query_row(
            "SELECT COALESCE(s.package_hash,''), s.revision, COALESCE(p.skill_md_text,'')
             FROM skills s LEFT JOIN packages p ON p.package_hash = s.package_hash
             WHERE s.skill_uuid = ?1 AND s.state = 'active'",
            params![skill_uuid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("Không tìm thấy Skill để chỉnh sửa."))?;

    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT OR REPLACE INTO editor_drafts (workspace_uuid, skill_uuid, base_hash, base_revision, draft_text, dirty, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
        params![workspace, skill_uuid, base_hash, base_rev, skill_md, now],
    )?;

    Ok(EditorDraftDto {
        skill_uuid: skill_uuid.to_string(),
        base_hash,
        base_revision: base_rev,
        draft_text: skill_md,
        dirty: false,
        updated_at: now,
    })
}

// A journal snapshot is compared under the same transaction as its mutation.
pub fn read_editor_draft(conn: &rusqlite::Connection, workspace: &str, skill: &str) -> AppResult<Option<EditorDraftDto>> {
    Ok(conn.query_row("SELECT skill_uuid,base_hash,base_revision,draft_text,dirty,updated_at FROM editor_drafts WHERE workspace_uuid=?1 AND skill_uuid=?2",params![workspace,skill],|r|Ok(EditorDraftDto{skill_uuid:r.get(0)?,base_hash:r.get(1)?,base_revision:r.get(2)?,draft_text:r.get(3)?,dirty:r.get::<_,i64>(4)?!=0,updated_at:r.get(5)?})).optional()?)
}
fn check_draft(conn: &rusqlite::Connection, workspace: &str, skill: &str, expected: &Option<EditorDraftDto>) -> AppResult<()> {
    if &read_editor_draft(conn,workspace,skill)? != expected { return Err(AppError::revision_mismatch("Bản nháp đã thay đổi. Nội dung đang được giữ lại.")); }
    Ok(())
}
fn finish_editor_save(conn: &rusqlite::Connection, workspace: &str, skill: &str, text: &str, hash: &str) -> AppResult<SkillDto> {
    let saved = fetch_skills_by_uuids_conn(conn,&[skill.into()],None)?.into_iter().next().ok_or_else(||AppError::not_found("Không tìm thấy Skill vừa lưu."))?;
    let newer=read_editor_draft(conn,workspace,skill)?.filter(|d|d.dirty && d.draft_text!=text);
    let journal_text=newer.as_ref().map(|d|d.draft_text.as_str()).unwrap_or(text);
    conn.execute("INSERT INTO editor_drafts(workspace_uuid,skill_uuid,base_hash,base_revision,draft_text,dirty,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(workspace_uuid,skill_uuid) DO UPDATE SET base_hash=excluded.base_hash,base_revision=excluded.base_revision,draft_text=excluded.draft_text,dirty=excluded.dirty,updated_at=excluded.updated_at",params![workspace,skill,hash,saved.revision,journal_text,newer.is_some() as i64,Utc::now().to_rfc3339()])?;
    Ok(saved)
}

pub fn editor_save_draft(db: &Database, skill_uuid: &str, draft_text: &str, dirty: bool) -> AppResult<()> {
    editor_save_draft_checked(db,skill_uuid,draft_text,dirty,None).map(|_|())
}
pub fn editor_save_draft_checked(db: &Database, skill_uuid: &str, draft_text: &str, dirty: bool, expected: Option<&EditorDraftDto>) -> AppResult<EditorDraftDto> {
    let workspace=db.get_meta("workspace_uuid")?.unwrap_or_else(||"default".into());
    let mut conn=db.conn.lock().unwrap();let tx=conn.transaction()?;
    if let Some(draft)=expected {check_draft(&tx,&workspace,skill_uuid,&Some(draft.clone()))?;}
    if tx.execute("UPDATE editor_drafts SET draft_text=?1,dirty=?2,updated_at=?3 WHERE workspace_uuid=?4 AND skill_uuid=?5",params![draft_text,dirty as i64,Utc::now().to_rfc3339(),workspace,skill_uuid])?!=1 {return Err(AppError::revision_mismatch("Phiên bản nháp không còn tồn tại. Nội dung chưa được ghi."));}
    let draft=read_editor_draft(&tx,&workspace,skill_uuid)?.unwrap();tx.commit()?;Ok(draft)
}
pub fn editor_discard_draft(db: &Database, skill_uuid: &str) -> AppResult<()> {
    editor_discard_draft_checked(db,skill_uuid,None)
}
pub fn editor_discard_draft_checked(db: &Database, skill_uuid: &str, expected: Option<&EditorDraftDto>) -> AppResult<()> {
    let workspace=db.get_meta("workspace_uuid")?.unwrap_or_else(||"default".into());
    let mut conn=db.conn.lock().unwrap();let tx=conn.transaction()?;
    if let Some(draft)=expected {check_draft(&tx,&workspace,skill_uuid,&Some(draft.clone()))?;}
    tx.execute("DELETE FROM editor_drafts WHERE workspace_uuid=?1 AND skill_uuid=?2",params![workspace,skill_uuid])?;tx.commit()?;Ok(())
}

pub fn get_pending_recovery_draft(db: &Database) -> AppResult<Option<EditorDraftDto>> {
    let workspace = db
        .get_meta("workspace_uuid")?
        .unwrap_or_else(|| "default".into());
    let conn = db.conn.lock().unwrap();
    let draft = conn
        .query_row(
            "SELECT skill_uuid, base_hash, base_revision, draft_text, dirty, updated_at
             FROM editor_drafts WHERE workspace_uuid = ?1 AND dirty = 1
             ORDER BY updated_at DESC LIMIT 1",
            params![workspace],
            |r| {
                Ok(EditorDraftDto {
                    skill_uuid: r.get(0)?,
                    base_hash: r.get(1)?,
                    base_revision: r.get(2)?,
                    draft_text: r.get(3)?,
                    dirty: r.get::<_, i64>(4)? != 0,
                    updated_at: r.get(5)?,
                })
            },
        )
        .optional()?;
    Ok(draft)
}

/// Commits editor draft following §22.1 (AC101–AC104, AC80):
/// - If `keep_separate == false`: checks active state & base_hash match.
///   - If only metadata changed (package_hash still == base_hash): saves content preserving latest metadata (AC80).
///   - If library package changed or skill moved to trash/purged: returns `Conflict` keeping draft intact (AC101, AC104).
/// - If `keep_separate == true`: builds new CAS package from pinned `base_hash` resources + draft SKILL.md,
///   creates a brand new Skill UUID without touching old owner/installations, clears recovery draft after commit (AC102).
pub fn editor_commit(
    db: &Database,
    skill_uuid: &str,
    draft_text: &str,
    base_hash: &str,
    keep_separate: bool,
) -> AppResult<EditorCommitResult> {
    editor_commit_checked(db,skill_uuid,draft_text,base_hash,keep_separate,None)
}

#[cfg(test)]
pub(super) mod editor_commit_probe {
    use std::{cell::RefCell, path::{Path, PathBuf}};

    struct Hook { root: PathBuf, skill: String, run: Box<dyn FnOnce()> }
    thread_local! { static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) }; }
    pub struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) { HOOK.with(|slot| { slot.borrow_mut().take(); }); }
    }
    pub fn install(root: PathBuf, skill: String, run: impl FnOnce() + 'static) -> Reset {
        HOOK.with(|slot| {
            let mut slot = slot.borrow_mut();
            assert!(slot.is_none(), "editor commit probe already installed");
            *slot = Some(Hook { root, skill, run: Box::new(run) });
        });
        Reset
    }
    pub fn after_snapshot(root: &Path, skill: &str) {
        let hook = HOOK.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.as_ref().is_some_and(|h| h.root == root && h.skill == skill) { slot.take() } else { None }
        });
        // Never hold the hook borrow or a database lock while the test waits for writer B.
        if let Some(hook) = hook { (hook.run)(); }
    }
}

pub fn editor_commit_checked(db: &Database, skill_uuid: &str, draft_text: &str, base_hash: &str, keep_separate: bool, expected: Option<&EditorDraftDto>) -> AppResult<EditorCommitResult> {
    let parsed = parse_and_validate_skill_md(draft_text)?;
    let cas = db.cas()?;
    if base_hash.len() != 64 || !base_hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::validation("Hash bản gốc không hợp lệ."));
    }
    let workspace=db.get_meta("workspace_uuid")?.unwrap_or_default();
    let snapshot=read_editor_draft(&db.conn.lock().unwrap(),&workspace,skill_uuid)?;
    if expected.is_some_and(|d|snapshot.as_ref()!=Some(d)) {return Err(AppError::revision_mismatch("Phiên bản nháp đã thay đổi."));}
    #[cfg(test)]
    editor_commit_probe::after_snapshot(&db.root_path(), skill_uuid);
    // A clean journal must not change the legacy caller's Conflict/KeepSeparate contract.
    // Checked sessions and dirty recovery drafts always retain their pinned base.
    if snapshot.as_ref().is_some_and(|d| (expected.is_some() || d.dirty) && d.base_hash != base_hash) {
        return Err(AppError::revision_mismatch("Bản gốc của nháp đã thay đổi."));
    }
    let base_dir_exists = cas.package_dir(base_hash).is_dir();

    // Query current state of original skill
    let current_info: Option<(String, Option<String>, String, Option<String>, String)> = {
        let conn = db.conn.lock().unwrap();
        conn.query_row(
            "SELECT state, package_hash, display_name, description_override, group_uuid
             FROM skills WHERE skill_uuid = ?1",
            params![skill_uuid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?
    };

    if !keep_separate {
        match &current_info {
            Some((state, Some(cur_hash), _, _, _)) if state == "active" && cur_hash == base_hash => {
                // Safe normal save (preserves latest metadata AC80)
                let stored = cas.store_updated_skill_md(base_hash, draft_text)?;
                if stored.package_hash == base_hash {
                    let mut conn=db.conn.lock().unwrap();let tx=conn.transaction()?;
                    if !tx.query_row("SELECT EXISTS(SELECT 1 FROM skills WHERE skill_uuid=?1 AND state='active' AND package_hash=?2)",params![skill_uuid,base_hash],|r|r.get::<_,bool>(0))? {return Err(AppError::revision_mismatch("Skill đã thay đổi. Bản nháp được giữ lại."));}
                    check_draft(&tx,&workspace,skill_uuid,&snapshot)?;
                    let skill=finish_editor_save(&tx,&workspace,skill_uuid,draft_text,base_hash)?;
                    tx.commit()?;drop(conn);
                    return Ok(EditorCommitResult::Unchanged { skill });
                }

                let now = Utc::now().to_rfc3339();
                let skill = {
                    let mut conn = db.conn.lock().unwrap();
                    let tx = conn.transaction()?;
                    check_draft(&tx,&workspace,skill_uuid,&snapshot)?;
                    store_package_metadata_tx(&tx, &stored)?;
                    let changed = tx.execute(
                        "UPDATE skills SET slug = ?1, package_hash = ?2, revision = revision + 1, updated_at = ?3
                         WHERE skill_uuid = ?4 AND state='active' AND package_hash=?5",
                        params![parsed.name, stored.package_hash, now, skill_uuid, base_hash],
                    )?;
                    if changed != 1 { return Err(AppError::validation("Gói đã thay đổi. Vui lòng đối chiếu lại.")); }
                    // Mark installations that still matched old hash as 'old' (update); modified stays modified (§7.4)
                    tx.execute(
                        "UPDATE physical_installations
                         SET integrity = CASE
                           WHEN observed_hash = ?1 THEN 'same'
                           WHEN observed_hash IS NULL THEN 'unknown'
                           WHEN observed_hash = ?2 OR integrity IN ('same','old') THEN 'old'
                           ELSE 'modified'
                         END
                         WHERE owner_skill_uuid = ?3",
                        params![stored.package_hash, base_hash, skill_uuid],
                    )?;
                    let (dname,doverride):(String,Option<String>)=tx.query_row(
                        "SELECT display_name,description_override FROM skills WHERE skill_uuid=?1",[skill_uuid],|r|Ok((r.get(0)?,r.get(1)?)))?;
                    let eff_desc = doverride.as_deref().unwrap_or(&parsed.description);
                    Database::upsert_skill_fts(&tx, skill_uuid, &dname, eff_desc, draft_text, true)?;
                    let skill=finish_editor_save(&tx,&workspace,skill_uuid,draft_text,&stored.package_hash)?;
                    tx.commit()?;
                    skill
                };
                return Ok(EditorCommitResult::Saved { skill });
            }
            Some((state, cur_hash, _, _, _)) => {
                let original_state = if state == "active" {
                    "active_modified".to_string()
                } else {
                    state.clone()
                };
                let reason = if state == "active" {
                    "Gói Skill trong thư viện đã thay đổi kể từ lúc bạn mở trình chỉnh sửa."
                } else {
                    "Skill gốc không còn hoạt động trong thư viện (đã chuyển vào thùng rác hoặc xóa hẳn)."
                };
                return Ok(EditorCommitResult::Conflict {
                    reason: reason.into(),
                    original_state,
                    base_hash: base_hash.to_string(),
                    current_hash: cur_hash.clone(),
                    has_base_package: base_dir_exists,
                });
            }
            None => {
                return Ok(EditorCommitResult::Conflict {
                    reason: "Skill gốc không còn tồn tại trong thư viện.".into(),
                    original_state: "purged".into(),
                    base_hash: base_hash.to_string(),
                    current_hash: None,
                    has_base_package: base_dir_exists,
                });
            }
        }
    }

    // keep_separate == true (§22.1, AC102, AC104)
    if !base_dir_exists {
        return Err(AppError::not_found(
            "Không còn gói tài nguyên gốc để lưu thành bản riêng. Bản nháp vẫn được giữ lại.",
        ));
    }
    let stored = cas.store_updated_skill_md(base_hash, draft_text)?;
    let new_uuid = uuid::Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    let (base_name, target_group) = match current_info {
        Some((_, _, dname, _, g)) => (dname, g),
        None => (parsed.name.clone(), UNGROUPED_UUID.to_string()),
    };
    let suffix = " (bản nháp)";
    let base_name = crate::core::validation::normalize_nfc(&base_name);
    let new_display_name = validate_display_name(&format!("{}{}",
        base_name.chars().take(256 - suffix.chars().count()).collect::<String>(), suffix))?;

    let skill = {
        let mut conn = db.conn.lock().unwrap();
        let tx = conn.transaction()?;
        check_draft(&tx,&workspace,skill_uuid,&snapshot)?;
        let grp_ok: i64 = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM groups WHERE group_uuid = ?1 AND deleted_at IS NULL)",
            params![target_group],
            |r| r.get(0),
        )?;
        let final_group = if grp_ok != 0 {
            target_group
        } else {
            UNGROUPED_UUID.to_string()
        };

        store_package_metadata_tx(&tx, &stored)?;
        // Drop upstream provenance because draft diverged (§22.1)
        tx.execute(
            "INSERT INTO skills (skill_uuid, display_name, description_override, group_uuid, slug, package_hash, source_json, revision, state, created_at, updated_at)
             VALUES (?1, ?2, NULL, ?3, ?4, ?5, NULL, 1, 'active', ?6, ?6)",
            params![new_uuid, new_display_name, final_group, parsed.name, stored.package_hash, now],
        )?;
        Database::upsert_skill_fts(&tx, &new_uuid, &new_display_name, &parsed.description, draft_text, true)?;
        tx.execute("DELETE FROM editor_drafts WHERE workspace_uuid=?1 AND skill_uuid=?2 AND base_hash=?3 AND draft_text=?4",params![workspace,skill_uuid,base_hash,draft_text])?;
        let skill=fetch_skills_by_uuids_conn(&tx,&[new_uuid.clone()],None)?.into_iter().next().ok_or_else(||AppError::not_found("Không tìm thấy Skill vừa tạo."))?;
        tx.commit()?;
        skill
    };
    Ok(EditorCommitResult::Saved { skill })
}

pub fn list_skill_files(db: &Database, skill_uuid: &str, subdir: Option<&str>) -> AppResult<Vec<FileTreeEntryDto>> {
    let skill = get_skill_by_uuid(db, skill_uuid)?;
    let cas = db.cas()?;
    cas.list_files(&skill.package_hash, subdir)
}

pub fn read_skill_file_preview(db: &Database, skill_uuid: &str, rel_path: &str) -> AppResult<FilePreviewDto> {
    let skill = get_skill_by_uuid(db, skill_uuid)?;
    let cas = db.cas()?;
    cas.read_file_preview(&skill.package_hash, rel_path)
}

pub fn skill_package_folder(db: &Database, skill_uuid: &str) -> AppResult<PathBuf> {
    let skill = get_skill_by_uuid(db, skill_uuid)?;
    let cas = db.cas()?;
    let dir = cas.package_dir(&skill.package_hash);
    if !dir.is_dir() {
        return Err(AppError::not_found("Thư mục gói Skill không tồn tại trên đĩa."));
    }
    Ok(dir)
}
