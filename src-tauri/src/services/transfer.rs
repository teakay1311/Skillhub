use chrono::Utc;
use sha2::{Digest, Sha256};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::core::cas::{inspect_package_dir, sanitize_relative_path};
use crate::core::db::{backups_missing, managed_backups, missing_backup_records, Database, MISSING_BACKUPS, PRIOR_ABSENCES};
use crate::core::error::{AppError, AppResult};
use crate::core::fs_atomic::{check_disk_headroom, copy_dir_safe, expand_user_path};
use crate::core::models::{
    ImportCandidateDto, ImportInspectDto, OperationRowResult, OperationSummaryDto,
    MAX_BACKUP_BYTES, MAX_BACKUP_FILES, MAX_BATCH_SKILLS, MAX_PACKAGE_BYTES, MAX_PACKAGE_DEPTH,
    MAX_PACKAGE_FILES, UNGROUPED_NAME, UNGROUPED_UUID,
};
use crate::core::validation::{
    detect_missing_standalone_references, normalize_key, parse_and_validate_skill_md,
};
use crate::services::library::{
    fetch_skills_by_state, get_skill_by_uuid, store_package_metadata_tx,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportDecisionInput {
    pub candidate_id: String,
    pub action: String, // skip | replace | keep_separate
}

/// Inspects local paths (ZIP files, standalone SKILL.md files, or directories) into staging (§5.1, AC09-AC11, AC63-AC65).
pub fn import_inspect(db: &Database, raw_paths: &[String]) -> AppResult<ImportInspectDto> {
    if raw_paths.is_empty() {
        return Err(AppError::validation("Chọn ít nhất một tệp hoặc thư mục để nhập."));
    }

    if db.root_path().join("staging").is_symlink() {
        return Err(AppError::validation("Thư mục nhập không hợp lệ."));
    }
    let staging_id = uuid::Uuid::new_v4().to_string();
    let root = db
        .root_path()
        .join("staging")
        .join(format!("import-{staging_id}"));
    db.begin_import(&staging_id, &root)?;
    let result = inspect_session(db, raw_paths, &root, &staging_id);
    if result.is_err() {
        finish_import(db, &staging_id, &root);
    }
    result
}

fn inspect_session(
    db: &Database,
    raw_paths: &[String],
    root: &Path,
    id: &str,
) -> AppResult<ImportInspectDto> {
    let staging_guard = tempfile::tempdir_in(root)?;
    let staging_root = staging_guard.path().to_path_buf();
    let final_dir = root.join("packages");
    let mut expected = HashMap::new();
    let mut source_names = Vec::new();
    let mut candidates = Vec::new();
    // Classification is one snapshot; import_commit still rechecks the actual destination.
    let skills = (fetch_skills_by_state(db, "active")?, fetch_skills_by_state(db, "trash")?);

    for (idx, raw) in raw_paths.iter().enumerate() {
        let path = PathBuf::from(raw);
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            source_names.push(name.to_string());
        }
        db.check_backup_path(&path)?;
        if !path.exists() {
            candidates.push(ImportCandidateDto {
                candidate_id: format!("cand-missing-{}", idx),
                display_name: raw.clone(),
                slug: String::new(),
                description: String::new(),
                package_hash: None,
                status: "invalid".into(),
                reason: "Không tìm thấy tệp hoặc thư mục nguồn.".into(),
                conflict_skill_uuid: None,
                conflict_skill_name: None,
                staging_dir: String::new(),
                files: Vec::new(),
            });
            continue;
        }

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();

        if path.is_file() && ext == "zip" {
            let sub = staging_root.join(format!("zip-{}", idx));
            match db.archive_file(&path, false).and_then(|file| extract_zip_file(file, &sub)) {
                Ok(()) => collect_skill_roots_in_dir(db, &sub, &mut candidates, true, &mut expected, &skills)?,
                Err(e) => {
                    candidates.push(ImportCandidateDto {
                        candidate_id: format!("cand-zip-err-{}", idx),
                        display_name: path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("archive.zip")
                            .to_string(),
                        slug: String::new(),
                        description: String::new(),
                        package_hash: None,
                        status: "invalid".into(),
                        reason: e.message,
                        conflict_skill_uuid: None,
                        conflict_skill_name: None,
                        staging_dir: String::new(),
                        files: Vec::new(),
                    });
                }
            }
        } else if path.is_file() && ext == "md" {
            // Standalone SKILL.md (§5.1, §16.1, AC64): import only this file, never grab sibling files silently
            let mut bytes = Vec::new();
            fs::File::open(&path)?.take(crate::core::models::MAX_SKILL_MD_BYTES + 1).read_to_end(&mut bytes)?;
            let oversized = bytes.len() as u64 > crate::core::models::MAX_SKILL_MD_BYTES;
            let raw_text = if oversized { String::new() } else { String::from_utf8(bytes).map_err(|_| AppError::validation("Không đọc được nội dung UTF-8 của SKILL.md."))? };
            let parsed = if oversized { Err(AppError::validation("SKILL.md vượt giới hạn 1 MiB.")) } else { parse_and_validate_skill_md(&raw_text) };
            match parsed {
                Ok(parsed) => {
                    let missing_refs = detect_missing_standalone_references(&raw_text);
                    let pkg_dir = staging_root.join(format!("md-{}", idx)).join(&parsed.name);
                    fs::create_dir_all(&pkg_dir)?;
                    fs::write(pkg_dir.join("SKILL.md"), raw_text.as_bytes())?;
                    let mut cand = classify_staged_skill_dir(db, &pkg_dir, true, &mut expected, &skills)?;
                    if !missing_refs.is_empty() && cand.status != "invalid" && cand.status != "sensitive" {
                        cand.status = "invalid".into();
                        cand.reason = format!(
                            "SKILL.md tham chiếu tài nguyên cục bộ ({}). Hãy chọn toàn bộ thư mục Skill thay vì chọn tệp rời.",
                            missing_refs.join(", ")
                        );
                    }
                    candidates.push(cand);
                }
                Err(e) => {
                    candidates.push(ImportCandidateDto {
                        candidate_id: format!("cand-md-err-{}", idx),
                        display_name: path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("SKILL.md")
                            .to_string(),
                        slug: String::new(),
                        description: String::new(),
                        package_hash: None,
                        status: "invalid".into(),
                        reason: e.message,
                        conflict_skill_uuid: None,
                        conflict_skill_name: None,
                        staging_dir: String::new(),
                        files: Vec::new(),
                    });
                }
            }
        } else if path.is_dir() {
            // Stage copy of selected directory root
            let dir_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("skill");
            let sub = staging_root.join(format!("dir-{}", idx)).join(dir_name);
            match copy_dir_safe(&path, &sub, MAX_PACKAGE_BYTES, MAX_PACKAGE_FILES, MAX_PACKAGE_DEPTH) {
                Ok(_) => collect_skill_roots_in_dir(db, &staging_root.join(format!("dir-{}", idx)), &mut candidates, true, &mut expected, &skills)?,
                Err(e) => {
                    candidates.push(ImportCandidateDto {
                        candidate_id: format!("cand-dir-err-{}", idx),
                        display_name: dir_name.to_string(),
                        slug: String::new(),
                        description: String::new(),
                        package_hash: None,
                        status: "invalid".into(),
                        reason: e.message,
                        conflict_skill_uuid: None,
                        conflict_skill_name: None,
                        staging_dir: String::new(),
                        files: Vec::new(),
                    });
                }
            }
        }
    }

    let valid_count = candidates.iter().filter(|c| c.status == "valid").count();
    let conflict_count = candidates
        .iter()
        .filter(|c| c.status == "conflict" || c.status == "trash_match")
        .count();

    let summary = if source_names.len() <= 3 {
        source_names.join(", ")
    } else {
        format!(
            "{} + {} tệp",
            source_names[..3].join(", "),
            source_names.len() - 3
        )
    };

    for candidate in &mut candidates {
        if !candidate.staging_dir.is_empty() {
            let relative = Path::new(&candidate.staging_dir)
                .strip_prefix(&staging_root)
                .map_err(|_| AppError::validation("Đường dẫn nhập không hợp lệ."))?;
            candidate.staging_dir = final_dir.join(relative).to_string_lossy().into_owned();
        }
    }
    crate::core::fs_atomic::atomic_publish_no_replace(&staging_root, &final_dir)?;
    // Bind the exact preview and target hashes to this session, outside the packages.
    let bytes = serde_json::to_vec(&(&candidates, &expected))?;
    fs::write(root.join("preview.json"), &bytes)?;
    let updated = db.conn.lock().unwrap().execute(
        "UPDATE op_journal SET op_type='import_preview',payload_json=json_set(payload_json,'$.digest',?2)
         WHERE operation_uuid=?1 AND op_type='import_inspect' AND status='running'",
        params![id, hex::encode(Sha256::digest(&bytes))],
    )?;
    if updated != 1 {
        return Err(AppError::validation("Phiên nhập không còn hợp lệ."));
    }
    Ok(ImportInspectDto {
        staging_id: id.to_owned(),
        source_summary: summary,
        candidates,
        valid_count,
        conflict_count,
    })
}

/// Safely extracts a ZIP archive enforcing zip-slip protection, no nested zip auto-extraction,
/// max 100 MiB uncompressed, max 5,000 files, max depth 32, no symlinks (AC09, AC65).
pub(crate) fn archive_mode(path: &Path) -> AppResult<u32> {
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(path)?.permissions().mode() & 0o111 != 0 { return Ok(0o755); }
    }
    Ok(0o644)
}

fn restore_mode(file: &fs::File, mode: Option<u32>) -> AppResult<()> {
    #[cfg(unix)] if mode.unwrap_or_default() & 0o111 != 0 {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

pub fn extract_zip_safe(zip_path: &Path, dest_root: &Path) -> AppResult<()> {
    extract_zip_file(fs::File::open(zip_path)?, dest_root)
}

pub(super) fn extract_zip_file(file: fs::File, dest_root: &Path) -> AppResult<()> {
    check_disk_headroom(dest_root, MAX_PACKAGE_BYTES)?;
    let mut archive = ZipArchive::new(file).map_err(|_| {
        AppError::security_blocked(
            "Không thể nhập Skill",
            "Gói ZIP không hợp lệ hoặc bị hỏng.",
        )
    })?;

    if archive.len() > MAX_PACKAGE_FILES {
        return Err(AppError::security_blocked(
            "Không thể nhập Skill",
            format!("Gói ZIP vượt quá giới hạn {} tệp.", MAX_PACKAGE_FILES),
        ));
    }

    fs::create_dir_all(dest_root)?;
    let mut total_uncompressed: u64 = 0;
    let mut seen_lower: HashSet<String> = HashSet::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|_| {
            AppError::security_blocked("Không thể nhập Skill", "Không thể đọc mục bên trong gói ZIP.")
        })?;
        let raw_name = entry.name().to_string();
        if raw_name.starts_with("__MACOSX/") || raw_name.ends_with(".DS_Store") {
            continue;
        }
        // Check symlink mode bit in unix_mode
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                return Err(AppError::security_blocked(
                    "Không thể nhập Skill",
                    format!("Gói ZIP chứa symlink không an toàn: {}", raw_name),
                ));
            }
        }
        let clean = sanitize_relative_path(&raw_name)?;
        if clean.split('/').count() > MAX_PACKAGE_DEPTH {
            return Err(AppError::security_blocked(
                "Không thể nhập Skill",
                "Gói ZIP vượt quá độ sâu thư mục tối đa (32 tầng).",
            ));
        }

        let target = dest_root.join(&clean);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }

        // Case-insensitive collision guard for APFS (§16.1)
        let lower_key = normalize_key(&clean);
        if !seen_lower.insert(lower_key) {
            return Err(AppError::security_blocked(
                "Không thể nhập Skill",
                format!("Gói ZIP chứa hai tệp trùng tên không phân biệt hoa thường: {}", clean),
            ));
        }

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out_file = fs::File::create_new(&target)?;
        let mut buf = [0u8; 32 * 1024];
        loop {
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total_uncompressed = total_uncompressed.saturating_add(n as u64);
            if total_uncompressed > MAX_PACKAGE_BYTES {
                let _ = fs::remove_dir_all(dest_root);
                return Err(AppError::security_blocked(
                    "Không thể nhập Skill",
                    "Gói ZIP vượt quá giới hạn 100 MiB giải nén (nghi ngờ archive bomb).",
                ));
            }
            out_file.write_all(&buf[..n])?;
        }
        restore_mode(&out_file, entry.unix_mode())?;
    }
    Ok(())
}

fn collect_skill_roots_in_dir(
    db: &Database,
    dir: &Path,
    out: &mut Vec<ImportCandidateDto>,
    require_folder_match: bool,
    expected: &mut HashMap<String, String>,
    skills: &(Vec<crate::core::models::SkillDto>, Vec<crate::core::models::SkillDto>),
) -> AppResult<()> {
    let mut found_roots: Vec<PathBuf> = Vec::new();

    for entry in WalkDir::new(dir).follow_links(false).max_depth(6) {
        let e=entry?;
        if e.file_type().is_file() && e.file_name().to_str() == Some("SKILL.md") {
            if let Some(parent) = e.path().parent() {
                found_roots.push(parent.to_path_buf());
            }
        }
    }

    found_roots.sort();
    let mut roots=Vec::new();
    for root in found_roots {
        if !roots.iter().any(|parent:&PathBuf| root.starts_with(parent)){roots.push(root);}
    }
    let found_roots=roots;
    if found_roots.is_empty() {
        out.push(ImportCandidateDto {
            candidate_id: format!("cand-empty-{}", uuid::Uuid::new_v4()),
            display_name: dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Thư mục")
                .to_string(),
            slug: String::new(),
            description: String::new(),
            package_hash: None,
            status: "invalid".into(),
            reason: "Thiếu tệp SKILL.md.".into(),
            conflict_skill_uuid: None,
            conflict_skill_name: None,
            staging_dir: String::new(),
            files: Vec::new(),
        });
        return Ok(());
    }

    for root in found_roots {
        out.push(classify_staged_skill_dir(db, &root, require_folder_match, expected, skills)?);
    }
    Ok(())
}

fn classify_staged_skill_dir(
    _db: &Database,
    pkg_dir: &Path,
    require_folder_match: bool,
    expected: &mut HashMap<String, String>,
    skills: &(Vec<crate::core::models::SkillDto>, Vec<crate::core::models::SkillDto>),
) -> AppResult<ImportCandidateDto> {
    let inspected = inspect_package_dir(pkg_dir, require_folder_match)?;
    let fallback_name = pkg_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Skill")
        .to_string();

    if let Some(err) = &inspected.validation_error {
        return Ok(ImportCandidateDto {
            candidate_id: uuid::Uuid::new_v4().to_string(),
            display_name: inspected
                .parsed
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or(fallback_name),
            slug: inspected
                .parsed
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            description: inspected
                .parsed
                .as_ref()
                .map(|p| p.description.clone())
                .unwrap_or_default(),
            package_hash: Some(inspected.package_hash),
            status: "invalid".into(),
            reason: err.clone(),
            conflict_skill_uuid: None,
            conflict_skill_name: None,
            staging_dir: pkg_dir.to_string_lossy().into_owned(),
            files: inspected.manifest.entries.iter().map(|e| e.path.clone()).collect(),
        });
    }

    if !inspected.safety_reasons.is_empty() {
        return Ok(ImportCandidateDto {
            candidate_id: uuid::Uuid::new_v4().to_string(),
            display_name: inspected.parsed.as_ref().unwrap().name.clone(),
            slug: inspected.parsed.as_ref().unwrap().name.clone(),
            description: inspected.parsed.as_ref().unwrap().description.clone(),
            package_hash: Some(inspected.package_hash),
            status: "sensitive".into(),
            reason: format!("Cần xem xét: {}", inspected.safety_reasons[0]),
            conflict_skill_uuid: None,
            conflict_skill_name: None,
            staging_dir: pkg_dir.to_string_lossy().into_owned(),
            files: inspected.manifest.entries.iter().map(|e| e.path.clone()).collect(),
        });
    }

    let parsed = inspected.parsed.as_ref().unwrap();
    let (active, trash) = skills;

    // Check exact hash match in active
    if let Some(same) = active.iter().find(|s| s.package_hash == inspected.package_hash) {
        return Ok(ImportCandidateDto {
            candidate_id: uuid::Uuid::new_v4().to_string(),
            display_name: parsed.name.clone(),
            slug: parsed.name.clone(),
            description: parsed.description.clone(),
            package_hash: Some(inspected.package_hash),
            status: "exact_duplicate".into(),
            reason: format!("Trùng hoàn toàn với '{}'", same.display_name),
            conflict_skill_uuid: Some(same.skill_uuid.clone()),
            conflict_skill_name: Some(same.display_name.clone()),
            staging_dir: pkg_dir.to_string_lossy().into_owned(),
            files: inspected.manifest.entries.iter().map(|e| e.path.clone()).collect(),
        });
    }

    // Check match in trash (§5.1: prefer restore over creating duplicate)
    if let Some(tr) = trash
        .iter()
        .find(|s| s.package_hash == inspected.package_hash || s.slug == parsed.name)
    {
        return Ok(ImportCandidateDto {
            candidate_id: uuid::Uuid::new_v4().to_string(),
            display_name: parsed.name.clone(),
            slug: parsed.name.clone(),
            description: parsed.description.clone(),
            package_hash: Some(inspected.package_hash),
            status: "trash_match".into(),
            reason: format!("Đã có bản trong thùng rác ('{}')", tr.display_name),
            conflict_skill_uuid: Some(tr.skill_uuid.clone()),
            conflict_skill_name: Some(tr.display_name.clone()),
            staging_dir: pkg_dir.to_string_lossy().into_owned(),
            files: inspected.manifest.entries.iter().map(|e| e.path.clone()).collect(),
        });
    }

    // Check slug or display_name conflict with different content (AC11)
    if let Some(conf) = active.iter().find(|s| {
        s.slug == parsed.name || normalize_key(&s.display_name) == normalize_key(&parsed.name)
    }) {
        let candidate_id = uuid::Uuid::new_v4().to_string();
        expected.insert(candidate_id.clone(), conf.package_hash.clone());
        return Ok(ImportCandidateDto {
            candidate_id,
            display_name: parsed.name.clone(),
            slug: parsed.name.clone(),
            description: parsed.description.clone(),
            package_hash: Some(inspected.package_hash),
            status: "conflict".into(),
            reason: format!("Trùng slug/tên với '{}' nhưng khác nội dung", conf.display_name),
            conflict_skill_uuid: Some(conf.skill_uuid.clone()),
            conflict_skill_name: Some(conf.display_name.clone()),
            staging_dir: pkg_dir.to_string_lossy().into_owned(),
            files: inspected.manifest.entries.iter().map(|e| e.path.clone()).collect(),
        });
    }

    Ok(ImportCandidateDto {
        candidate_id: uuid::Uuid::new_v4().to_string(),
        display_name: parsed.name.clone(),
        slug: parsed.name.clone(),
        description: parsed.description.clone(),
        package_hash: Some(inspected.package_hash),
        status: "valid".into(),
        reason: "Hợp lệ".into(),
        conflict_skill_uuid: None,
        conflict_skill_name: None,
        staging_dir: pkg_dir.to_string_lossy().into_owned(),
        files: inspected.manifest.entries.iter().map(|e| e.path.clone()).collect(),
    })
}

fn require_import_group(conn: &rusqlite::Connection, id: &str) -> AppResult<()> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM groups WHERE group_uuid=?1 AND deleted_at IS NULL)",
        [id], |row| row.get(0),
    )?;
    if !exists {
        return Err(AppError::validation("Nhóm đích không còn tồn tại. Vui lòng chọn lại nhóm."));
    }
    Ok(())
}

// Exactly one of cancel and commit can acquire a preview. Never remove another owner's staging.
fn import_root(db: &Database, id: &str) -> AppResult<PathBuf> {
    let uuid = uuid::Uuid::parse_str(id).map_err(|_| AppError::validation("Mã nhập không hợp lệ."))?;
    Ok(db.root_path().join("staging").join(format!("import-{uuid}")))
}

fn claim_import(db: &Database, id: &str) -> AppResult<(PathBuf, String)> {
    let root = import_root(db, id)?;
    let digest = db
        .claim_preview(id, &root, false)?
        .ok_or_else(|| AppError::validation("Phiên nhập đã kết thúc."))?;
    Ok((root, digest))
}

fn finish_import(db: &Database, id: &str, root: &Path) {
    // Leave interrupted cleanup recoverable without reporting a committed write as failed.
    if let Err(err) = db.finish_import_session(id, root) {
        let _ = db.append_log("import", "Chưa dọn xong phiên nhập", &err.message);
    }
}

pub fn import_cancel(db: &Database, id: &str) -> AppResult<()> {
    db.claim_preview(id, &import_root(db, id)?, true)?;
    Ok(())
}

pub fn import_commit(
    db: &Database,
    staging_id: &str,
    target_group_uuid: &str,
    candidates: &[ImportCandidateDto],
    decisions: &[ImportDecisionInput],
) -> AppResult<OperationSummaryDto> {
    let (root, digest) = claim_import(db, staging_id)?;
    let result = (|| {
        if db.root_path().join("staging").is_symlink()
            || root.is_symlink()
            || root.join("preview.json").is_symlink()
            || root.join("packages").is_symlink()
        {
            return Err(AppError::validation("Thư mục nhập không hợp lệ."));
        }
        let bytes = fs::read(root.join("preview.json"))?;
        if hex::encode(Sha256::digest(&bytes)) != digest {
            return Err(AppError::validation(
                "Dữ liệu kiểm tra đã thay đổi. Vui lòng nhập lại.",
            ));
        }
        let (preview, expected): (Vec<ImportCandidateDto>, HashMap<String, String>) =
            serde_json::from_slice(&bytes)?;
        if candidates.len() > MAX_BATCH_SKILLS
            || serde_json::to_vec(&preview)? != serde_json::to_vec(candidates)?
        {
            return Err(AppError::validation(
                "Danh sách nhập không hợp lệ. Vui lòng nhập lại.",
            ));
        }
        commit_session(
            db,
            staging_id,
            target_group_uuid,
            &preview,
            decisions,
            &expected,
            &root.join("packages").canonicalize()?,
        )
    })();
    finish_import(db, staging_id, &root);
    result
}

const CHANGED: &str = "Skill đã thay đổi kể từ khi kiểm tra. Nội dung hiện tại được giữ nguyên. Vui lòng nhập lại để xem phiên bản mới nhất.";

fn validated_stage_path(root: &Path, cand: &ImportCandidateDto) -> AppResult<Option<PathBuf>> {
    let path = PathBuf::from(&cand.staging_dir).canonicalize()?;
    if !path.starts_with(root) {
        return Err(AppError::validation("Ứng viên không thuộc lần nhập này."));
    }
    let pkg = inspect_package_dir(&path, true)?;
    if cand.package_hash.as_ref() != Some(&pkg.package_hash)
        || pkg.validation_error.is_some()
        || !pkg.safety_reasons.is_empty()
    {
        return Ok(None);
    }
    Ok(Some(path))
}

// One snapshot and archive for all eligible replacements, before the first library write.
fn prepare_replacements(
    db: &Database,
    id: &str,
    root: &Path,
    candidates: &[ImportCandidateDto],
    actions: &HashMap<&str, &str>,
    expected: &HashMap<String, String>,
    lines: &mut Vec<String>,
) -> HashMap<String, Result<String, String>> {
    let mut checks = HashMap::new();
    let mut counts = HashMap::new();
    let replacements: Vec<_> = candidates
        .iter()
        .filter(|c| actions.get(c.candidate_id.as_str()) == Some(&"replace") && c.status == "conflict")
        .collect();
    if replacements.is_empty() {
        return checks;
    }
    for cand in &replacements {
        *counts.entry(&cand.conflict_skill_uuid).or_insert(0usize) += 1;
    }
    let backup = (|| -> AppResult<()> {
        let manifest = local_snapshot(db)?;
        let active: HashMap<_, _> = manifest
            .skills
            .iter()
            .filter(|s| s["state"] == "active")
            .filter_map(|s| Some((s["skill_uuid"].as_str()?, s["package_hash"].as_str()?)))
            .collect();
        for cand in &replacements {
            let key = &cand.candidate_id;
            let target = cand.conflict_skill_uuid.as_deref().unwrap_or("");
            if counts[&cand.conflict_skill_uuid] > 1 {
                checks.insert(
                    key.clone(),
                    Err("Nhiều gói cùng thay thế một Skill. Vui lòng chọn lại.".into()),
                );
            } else if !expected
                .get(key)
                .is_some_and(|h| !h.is_empty() && active.get(target) == Some(&h.as_str()))
            {
                checks.insert(key.clone(), Err(CHANGED.into()));
            } else {
                match validated_stage_path(root, cand) {
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        checks.insert(key.clone(), Err("Gói đã thay đổi hoặc không an toàn.".into()));
                    }
                    Err(e) => {
                        checks.insert(key.clone(), Err(e.message));
                    }
                }
            }
        }
        if checks.len() == replacements.len() {
            return Ok(());
        }
        db.ensure_backups_dir()?;
        let dir = db.backups_dir().join("pre-import-replace");
        if db.backups_dir().is_symlink() || dir.is_symlink() {
            return Err(AppError::validation("Thư mục sao lưu không hợp lệ."));
        }
        fs::create_dir_all(&dir)?;
        let (path, _) = write_verified_archive(db, &dir, "pre_import_replace", &manifest, Some(id), None)?;
        for c in &replacements {
            if let Some(hash) = expected.get(&c.candidate_id) {
                checks
                    .entry(c.candidate_id.clone())
                    .or_insert_with(|| Ok(hash.clone()));
            }
        }
        lines.push(format!("Bản sao lưu trước khi thay thế: {}", path.display()));
        Ok(())
    })();
    if let Err(e) = backup {
        for cand in replacements {
            checks.entry(cand.candidate_id.clone()).or_insert_with(|| {
                Err(format!(
                    "Không thể sao lưu thư viện trước khi thay thế. Skill hiện tại được giữ nguyên. {}",
                    e.message
                ))
            });
        }
    }
    checks
}

fn commit_session(
    db: &Database,
    staging_id: &str,
    target_group_uuid: &str,
    candidates: &[ImportCandidateDto],
    decisions: &[ImportDecisionInput],
    expected: &HashMap<String, String>,
    stage_root: &Path,
) -> AppResult<OperationSummaryDto> {
    let cas = db.cas()?;
    let decision_map: HashMap<&str, &str> = decisions
        .iter()
        .map(|d| (d.candidate_id.as_str(), d.action.as_str()))
        .collect();

    let mut imported = 0usize;
    let mut skipped = 0usize;
    let mut errors = 0usize;
    let mut lines = Vec::new();
    let mut rows = Vec::new();
    if decision_map.len() != decisions.len() {
        return Err(AppError::validation(
            "Quyết định nhập bị trùng. Vui lòng nhập lại.",
        ));
    }
    let checks = prepare_replacements(
        db,
        staging_id,
        stage_root,
        candidates,
        &decision_map,
        expected,
        &mut lines,
    );

    for cand in candidates {
        match cand.status.as_str() {
            "invalid" | "sensitive" | "exact_duplicate" => {
                skipped += 1;
                lines.push(format!("{} · Bỏ qua ({})", cand.display_name, cand.reason));
                rows.push(OperationRowResult {
                    label: cand.display_name.clone(),
                    agent: String::new(),
                    scope: "Library".into(),
                    target_path: String::new(),
                    status: "skipped".into(),
                    reason: cand.reason.clone(),
                });
                continue;
            }
            _ => {}
        }

        let action = decision_map
            .get(cand.candidate_id.as_str())
            .copied()
            .unwrap_or(if cand.status == "valid" { "import" } else { "skip" });

        if action == "skip" {
            skipped += 1;
            lines.push(format!("{} · Bỏ qua theo lựa chọn", cand.display_name));
            continue;
        }

        let outcome = (|| -> AppResult<()> {
            let replacement = match checks.get(&cand.candidate_id) {
                Some(Err(msg)) => return Err(AppError::validation(msg.clone())),
                Some(Ok(hash)) => Some(hash),
                None => None,
            };
            let Some(stage_path) = validated_stage_path(stage_root, cand)? else {
                skipped += 1;
                lines.push(format!("{} · Bị chặn sau kiểm tra lại", cand.display_name));
                return Ok(());
            };
            // Only newly created skills use the selected group. Replace retains its original group.
            match action {
                "import" | "keep_separate" => {
                    require_import_group(&db.conn.lock().unwrap(), target_group_uuid)?
                }
                "replace" if cand.status == "trash_match" => {
                    return Err(AppError::validation(
                        "Hãy khôi phục bản trong Thùng rác hoặc chọn giữ riêng.",
                    ))
                }
                "replace" if replacement.is_some() && cand.conflict_skill_uuid.is_some() => {}
                _ => {
                    return Err(AppError::validation(
                        "Quyết định nhập hoặc Skill đích không hợp lệ.",
                    ))
                }
            }
            let stored = cas.store_package(&stage_path, true)?;
            if cand.package_hash.as_deref() != Some(&stored.package_hash) {
                return Err(AppError::validation("Gói đã thay đổi."));
            }
            let parsed = stored
                .parsed
                .as_ref()
                .ok_or_else(|| AppError::validation("Thiếu YAML hợp lệ."))?;

            let now = Utc::now().to_rfc3339();
            let mut conn = db.conn.lock().unwrap();
            let tx = conn.transaction()?;
            if action != "replace" {
                require_import_group(&tx, target_group_uuid)?;
            }
            store_package_metadata_tx(&tx, &stored)?;

            if let (Some(old_hash), Some(target_uuid)) = (replacement, &cand.conflict_skill_uuid) {
                let changed = tx.execute(
                    "UPDATE skills SET slug = ?1, package_hash = ?2, revision = revision + 1, updated_at = ?3
                     WHERE skill_uuid = ?4 AND state = 'active' AND package_hash = ?5",
                    params![parsed.name, stored.package_hash, now, target_uuid, old_hash],
                )?;
                if changed != 1 {
                    return Err(AppError::revision_mismatch(CHANGED));
                }
                tx.execute(
                        "UPDATE physical_installations
                         SET integrity = CASE WHEN observed_hash IS NULL THEN 'unknown' WHEN observed_hash = ?1 THEN 'same' WHEN observed_hash = ?2 OR integrity IN ('old','same') THEN 'old' ELSE 'modified' END
                         WHERE owner_skill_uuid = ?3",
                    params![stored.package_hash, old_hash, target_uuid],
                )?;
                let (name, desc): (String, String) = tx.query_row(
                    "SELECT display_name,COALESCE(description_override,?2) FROM skills WHERE skill_uuid=?1",
                    params![target_uuid, parsed.description],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                Database::upsert_skill_fts(&tx, target_uuid, &name, &desc, &stored.skill_md_text, true)?;
                tx.commit()?;
                imported += 1;
                lines.push(format!("{} · Đã thay thế bản trong thư viện", cand.display_name));
                return Ok(());
            }

            let new_uuid = uuid::Uuid::new_v4().to_string();
            let display_name = if action == "keep_separate" {
                format!("{} (bản nhập)", parsed.name)
            } else {
                parsed.name.clone()
            };
            tx.execute(
            "INSERT INTO skills (skill_uuid, display_name, description_override, group_uuid, slug, package_hash, source_json, revision, state, created_at, updated_at)
             VALUES (?1, ?2, NULL, ?3, ?4, ?5, NULL, 1, 'active', ?6, ?6)",
            params![new_uuid, display_name, target_group_uuid, parsed.name, stored.package_hash, now],
        )?;
            Database::upsert_skill_fts(
                &tx,
                &new_uuid,
                &display_name,
                &parsed.description,
                &stored.skill_md_text,
                true,
            )?;
            tx.commit()?;
            imported += 1;
            lines.push(format!("{} · Đã nhập vào thư viện", display_name));
            Ok(())
        })();
        if let Err(e) = outcome {
            errors += 1;
            lines.push(format!("{} · Lỗi: {}", cand.display_name, e.message));
            rows.push(OperationRowResult {
                label: cand.display_name.clone(),
                agent: String::new(),
                scope: "Library".into(),
                target_path: String::new(),
                status: "error".into(),
                reason: e.message,
            });
        }
    }

    let msg = format!(
        "Đã nhập {} Skill · {} bỏ qua · {} lỗi.",
        imported, skipped, errors
    );
    let _ = db.append_log("import", "Kết quả nhập", &msg);

    Ok(OperationSummaryDto {
        operation_id: staging_id.to_string(),
        title: "Kết quả nhập".into(),
        message: msg,
        ok_count: imported,
        linked_count: 0,
        skipped_count: skipped,
        error_count: errors,
        cancelled: false,
        rows,
        lines,
    })
}

// Both names are siblings. Pin the directory before checking the staged
// inode so that changing a parent alias cannot redirect the rename.
#[cfg(target_os = "macos")]
fn rename_archive(
    db: &Database,
    stage: &Path,
    destination: &Path,
    expected: &fs::Metadata,
) -> AppResult<std::io::Result<()>> {
    use std::os::fd::AsRawFd;
    let invalid = || AppError::validation("Thư mục lưu ZIP đã thay đổi.");
    let parent = stage.parent().ok_or_else(invalid)?;
    if destination.parent() != Some(parent) {
        return Err(invalid());
    }
    db.check_backup_path(parent)?;
    let directory = fs::File::open(parent)?;
    db.check_archive_file(stage, expected)?;
    db.check_backup_path(destination)?;
    if identity(&directory.metadata()?) != identity(&fs::metadata(parent)?) {
        return Err(invalid());
    }
    Ok(crate::core::fs_atomic::rename_exclusive_at(
        directory.as_raw_fd(),
        Path::new(stage.file_name().ok_or_else(invalid)?),
        Path::new(destination.file_name().ok_or_else(invalid)?),
    ))
}

fn publish_archive(
    db: &Database,
    stage: &Path,
    destination: &Path,
    expected: &fs::Metadata,
) -> AppResult<()> {
    #[cfg(target_os = "macos")]
    match rename_archive(db, stage, destination, expected)? {
        Ok(()) => return db.check_archive_file(destination, expected),
        Err(e) if unsupported_operation(&e) => {}
        Err(e) => return Err(e.into()),
    }
    db.check_archive_file(stage, expected)?;
    db.check_backup_path(destination)?;
    finish_archive(stage, destination, fs::hard_link(stage, destination))?;
    Ok(())
}

fn finish_archive(stage: &Path, destination: &Path, link: std::io::Result<()>) -> std::io::Result<()> {
    match link {
        Ok(()) => {}
        Err(e) if unsupported_operation(&e) => copy_archive_exclusive(stage, destination)?,
        Err(e) => return Err(e),
    }
    fs::remove_file(stage)
}

fn unsupported_operation(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::Unsupported
        || matches!(error.raw_os_error(), Some(libc::ENOTSUP | libc::ENOSYS | libc::EINVAL))
}

fn copy_archive_exclusive(stage: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let mut input = fs::File::open(stage)?;
    let expected = input.metadata()?.len();
    let mut output = fs::File::create_new(destination)?;
    let written = (|| {
        let count = std::io::copy(&mut input, &mut output)?;
        output.sync_all()?;
        let file = output.metadata()?;
        let path = fs::symlink_metadata(destination)?;
        if count != expected || file.len() != expected || (file.dev(), file.ino()) != (path.dev(), path.ino()) {
            return Err(std::io::Error::other("Tệp đích đã thay đổi hoặc chưa ghi đủ dữ liệu."));
        }
        Ok(())
    })();
    if written.is_err() {
        if let (Ok(file), Ok(path)) = (output.metadata(), fs::symlink_metadata(destination)) {
            if file.ino() != 0 && (file.dev(), file.ino()) == (path.dev(), path.ino()) {
                let _ = fs::remove_file(destination);
            }
        }
    }
    written
}

// A user-selected output inside backups can also recreate its missing parent.
fn ensure_output_directory(db: &Database, dest: &Path) -> AppResult<()> {
    if db.check_backup_path(dest)?
        || crate::core::fs_atomic::canonicalize_best_effort(dest)
            .starts_with(db.root_path().canonicalize()?.join("backups"))
    {
        db.ensure_backups_dir()?;
    }
    fs::create_dir_all(dest)?;
    db.check_backup_path(dest)?;
    Ok(())
}

/// Exports selected skills to ZIP or directory without overwriting existing destination (AC31).
pub fn export_skills(
    db: &Database,
    skill_uuids: &[String],
    format: &str,
    raw_dest: &str,
) -> AppResult<OperationSummaryDto> {
    if skill_uuids.is_empty() {
        return Err(AppError::validation("Chọn ít nhất một Skill để xuất."));
    }
    if skill_uuids.len() > MAX_BATCH_SKILLS {
        return Err(AppError::validation(format!(
            "Mỗi lần chỉ xuất tối đa {} Skill.",
            MAX_BATCH_SKILLS
        )));
    }
    let dest = expand_user_path(raw_dest)?;
    db.check_backup_path(&dest)?;
    let explicit_zip = format.eq_ignore_ascii_case("zip") && !dest.is_dir() && dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    let dest_dir = if explicit_zip { dest.parent().ok_or_else(|| AppError::validation("Đường dẫn ZIP không hợp lệ."))?.to_owned() } else { dest.clone() };
    ensure_output_directory(db, &dest_dir)?;

    let cas = db.cas()?;
    let mut skills = Vec::new();
    let mut total_bytes: u64 = 0;
    for id in skill_uuids {
        let sk = get_skill_by_uuid(db, id)?;
        total_bytes = total_bytes.saturating_add(sk.byte_size);
        skills.push(sk);
    }
    check_disk_headroom(&dest_dir, total_bytes)?;

    let mut lines = Vec::new();
    let mut used_folder_names: HashSet<String> = HashSet::new();

    if format.eq_ignore_ascii_case("ZIP") {
        let base_name = if explicit_zip { dest.file_name().unwrap().to_string_lossy().into_owned() } else if skills.len() == 1 {
            format!("{}.zip", skills[0].slug)
        } else {
            format!("skills-export-{}.zip", Utc::now().format("%Y%m%d-%H%M%S"))
        };
        let zip_path = unique_non_overwrite_path(&dest_dir, &base_name);
        let stage_zip = dest_dir.join(format!(".export-{}.tmp", uuid::Uuid::new_v4()));

        let file = db.archive_file(&stage_zip, true)?;
        let stage_meta = file.metadata()?;
        let write_res = (|| -> AppResult<()> {
            let mut zip = ZipWriter::new(file);
            let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

            for sk in &skills {
                let pkg_dir = cas.package_dir(&sk.package_hash);
                let folder = unique_slug_folder(&sk.slug, &mut used_folder_names);
                for entry in WalkDir::new(&pkg_dir).follow_links(false) {
                    let entry = entry.map_err(|e| AppError::internal(e.to_string()))?;
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    let rel = entry.path().strip_prefix(&pkg_dir).unwrap();
                    let rel_str = rel
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    zip.start_file(format!("{}/{}", folder, rel_str), options.unix_permissions(archive_mode(entry.path())?))
                        .map_err(|e| AppError::internal(e.to_string()))?;
                    let data = fs::read(entry.path())?;
                    zip.write_all(&data)?;
                }
            }
            zip.finish().map_err(|e| AppError::internal(e.to_string()))?.sync_all()?;
            publish_archive(db, &stage_zip, &zip_path, &stage_meta)?;
            Ok(())
        })();

        if let Err(e) = write_res {
            if db.check_archive_file(&stage_zip, &stage_meta).is_ok() {
                let _ = fs::remove_file(&stage_zip);
            }
            return Err(e);
        }
        lines.push(format!("Tệp xuất: {}", zip_path.display()));
    } else {
        for sk in &skills {
            let pkg_dir = cas.package_dir(&sk.package_hash);
            let folder = unique_slug_folder(&sk.slug, &mut used_folder_names);
            let target = unique_non_overwrite_path(&dest_dir, &folder);
            let stage=tempfile::tempdir_in(&dest_dir)?;
            let package=stage.path().join("package");
            copy_dir_safe(&pkg_dir, &package, MAX_PACKAGE_BYTES, MAX_PACKAGE_FILES, MAX_PACKAGE_DEPTH)?;
            db.check_backup_path(&target)?;
            crate::core::fs_atomic::atomic_publish_no_replace(&package,&target)?;
            lines.push(format!("{} → {}", sk.display_name, target.display()));
        }
    }

    let msg = format!("Đã xuất {} Skill dạng {}.", skills.len(), format);
    let _ = db.append_log("export", "Kết quả xuất", &msg);

    Ok(OperationSummaryDto {
        operation_id: uuid::Uuid::new_v4().to_string(),
        title: "Kết quả xuất".into(),
        message: msg,
        ok_count: skills.len(),
        linked_count: 0,
        skipped_count: 0,
        error_count: 0,
        cancelled: false,
        rows: Vec::new(),
        lines,
    })
}

fn unique_slug_folder(slug: &str, used: &mut HashSet<String>) -> String {
    let base = if slug.is_empty() { "skill" } else { slug };
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let mut i = 2;
    loop {
        let cand = format!("{}-{}", base, i);
        if used.insert(cand.clone()) {
            return cand;
        }
        i += 1;
    }
}

fn unique_non_overwrite_path(dir: &Path, file_name: &str) -> PathBuf {
    let direct = dir.join(file_name);
    if !direct.exists() {
        return direct;
    }
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name);
    let ext = Path::new(file_name)
        .extension()
        .and_then(|s| s.to_str());
    let mut i = 2;
    loop {
        let name = match ext {
            Some(e) => format!("{}-{}.{}", stem, i, e),
            None => format!("{}-{}", stem, i),
        };
        let p = dir.join(name);
        if !p.exists() {
            return p;
        }
        i += 1;
    }
}

pub const BACKUP_FORMAT_VERSION: &str = "1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub schema_version: String,
    pub created_at: String,
    pub groups: Vec<serde_json::Value>,
    pub skills: Vec<serde_json::Value>,
    pub catalog_repos: Option<Vec<serde_json::Value>>,
    pub package_hashes: Vec<String>,
}

/// Creates a real local backup ZIP with manifest + SHA-256 + CAS packages, zero tokens (§5.4, AC32).
pub fn create_local_backup(
    db: &Database,
    raw_dest_dir: &str,
    kind: &str,
) -> AppResult<(PathBuf, String)> {
    let dest_dir = expand_user_path(raw_dest_dir)?;
    db.check_backup_path(&dest_dir)?;
    let manifest = local_snapshot(db)?;
    write_backup(db, &dest_dir, kind, &manifest)
}

#[derive(Clone, Serialize, Deserialize)]
struct PreDownloadBackup {
    version: u32,
    batch_id: String,
    scope: String,
    fingerprint: String,
    created_at: String,
    backup_id: String,
    path: PathBuf,
    stage: PathBuf,
    stage_identity: Option<(u64,u64)>,
    manifest_hash: String,
    digest: Option<String>,
    size: Option<u64>,
    phase: String,
}

fn snapshot_fingerprint(manifest: &BackupManifest) -> AppResult<String> {
    let mut sorted = manifest.clone();
    sorted.created_at.clear();
    sorted.groups.sort_by_key(|v|v["group_uuid"].as_str().unwrap_or_default().to_owned());
    sorted.skills.sort_by_key(|v|v["skill_uuid"].as_str().unwrap_or_default().to_owned());
    if let Some(repos)=&mut sorted.catalog_repos {repos.sort_by_key(|v|v["repo_id"].as_str().unwrap_or_default().to_owned());}
    sorted.package_hashes.sort();
    Ok(hex::encode(Sha256::digest(serde_json::to_vec(&sorted)?)))
}

pub(super) fn local_backup_fingerprint(db:&Database)->AppResult<String> {snapshot_fingerprint(&local_snapshot(db)?)}

fn verify_pre_download(db:&Database, receipt:&mut PreDownloadBackup, path:&Path) -> AppResult<()> {
    let mut file=db.archive_file(path,false)?;
    let identity=file.metadata()?;
    let mut hash=Sha256::new();
    std::io::copy(&mut file,&mut hash)?;
    let digest=hex::encode(hash.finalize());
    if receipt.digest.as_ref().is_some_and(|old|old!=&digest) || receipt.size.is_some_and(|size|size!=identity.len()) {
        return Err(AppError::validation("ZIP bảo vệ trước thay thế đã bị đổi."));
    }
    let stage=tempfile::tempdir_in(db.root_path().join("staging"))?;
    let (manifest,_)=inspect_backup(db,path,stage.path())?;
    if snapshot_fingerprint(&manifest)?!=receipt.fingerprint
        || hex::encode(Sha256::digest(serde_json::to_vec_pretty(&manifest)?))!=receipt.manifest_hash {
        return Err(AppError::validation("ZIP không bảo vệ đúng snapshot thư viện."));
    }
    db.check_archive_file(path,&identity)?;
    receipt.digest=Some(digest);
    receipt.size=Some(identity.len());
    Ok(())
}

/// One verified full-library ZIP per reviewed replacement batch, including retry/restart.
pub(super) fn ensure_pre_download_backup(db:&Database, store:&str, scope:&str, expected:Option<&str>) -> AppResult<()> {
    db.ensure_backups_dir()?;
    use std::os::unix::fs::MetadataExt;
    let active_key=format!("pre_download_backup_{store}");
    let key=format!("{active_key}_pending");
    let mut manifest=local_snapshot(db)?;
    let fingerprint=snapshot_fingerprint(&manifest)?;
    if expected.is_some_and(|old|old!=fingerprint) {return Err(AppError::revision_mismatch("Dữ liệu thay thế đổi sau khi xác nhận. Hãy đối chiếu lại."));}
    let active:Option<PreDownloadBackup>=db.get_meta(&active_key)?.map(|raw|serde_json::from_str(&raw)).transpose()?;
    let previous:Option<PreDownloadBackup>=db.get_meta(&key)?.map(|raw|serde_json::from_str(&raw)).transpose()?.or(active);
    if let Some(old)=&previous {
        if old.version!=2 && old.scope==scope && old.phase!="consumed" {
            return Err(AppError::revision_mismatch("Bản bảo vệ cũ cần đối chiếu lại theo snapshot mới. Hãy mở lại phương án đồng bộ."));
        }
        if old.scope!=scope || old.version!=2 || old.phase=="consumed" {
            if matches!(old.phase.as_str(),"verified"|"consumed") {
                let mut verified=old.clone();verify_pre_download(db,&mut verified,&old.path)?;
            }
            db.set_meta(&format!("pre_download_backup_history_{store}_{}",old.batch_id),&serde_json::to_string(old)?)?;
        }
    }
    let mut receipt=match previous {
        Some(r) if r.version==2 && r.scope==scope && r.fingerprint==fingerprint && r.phase!="consumed" => r,
        Some(r) if r.scope==scope && r.phase!="consumed" => return Err(AppError::revision_mismatch("Snapshot của lô backup đã đổi. Hãy mở lại phương án đồng bộ.")),
        _=>{
            let batch_id=uuid::Uuid::new_v4().to_string();
            let dir=db.backups_dir();
            PreDownloadBackup {version:2,batch_id:batch_id.clone(),scope:scope.into(),fingerprint,
                created_at:manifest.created_at.clone(),backup_id:uuid::Uuid::new_v4().to_string(),
                path:dir.join(format!("skillhub-pre-cloud-download-{batch_id}.zip")),
                stage:dir.join(format!(".pre-cloud-download-{batch_id}.tmp")),stage_identity:None,
                manifest_hash:hex::encode(Sha256::digest(serde_json::to_vec_pretty(&manifest)?)),
                digest:None,size:None,phase:"prepared".into()}
        }
    };
    manifest.created_at=receipt.created_at.clone();
    // HashSet/SQL order is not an archive identity. Rebuild the original stable ordering.
    manifest.groups.sort_by_key(|v|v["group_uuid"].as_str().unwrap_or_default().to_owned());
    manifest.skills.sort_by_key(|v|v["skill_uuid"].as_str().unwrap_or_default().to_owned());
    if let Some(repos)=&mut manifest.catalog_repos {repos.sort_by_key(|v|v["repo_id"].as_str().unwrap_or_default().to_owned());}
    manifest.package_hashes.sort();
    let expected_hash=hex::encode(Sha256::digest(serde_json::to_vec_pretty(&manifest)?));
    if receipt.phase=="prepared" && receipt.stage_identity.is_none() {receipt.manifest_hash=expected_hash.clone();}
    if receipt.manifest_hash!=expected_hash {return Err(AppError::revision_mismatch("Snapshot backup đã thay đổi."));}
    db.set_meta(&key,&serde_json::to_string(&receipt)?)?;
    if receipt.path.try_exists()? {
        let path=receipt.path.clone();
        verify_pre_download(db,&mut receipt,&path)?;
    } else {
        if receipt.phase=="verified" || receipt.phase=="consumed" {return Err(AppError::validation("Thiếu ZIP đã xác nhận. Dừng thay thế thư viện."));}
        let mut recovered=false;
        if receipt.stage.try_exists()? {
            let meta=fs::symlink_metadata(&receipt.stage)?;
            if receipt.stage_identity==Some((meta.dev(),meta.ino())) && meta.is_file() {
                let path=receipt.stage.clone();
                if verify_pre_download(db,&mut receipt,&path).is_ok() {
                    publish_archive(db,&path,&receipt.path,&meta)?;
                    recovered=true;
                } else {
                    // Only our recorded incomplete file may be removed; preserve unknown paths.
                    db.check_archive_file(&path,&meta)?;
                    fs::remove_file(path)?;
                }
            } else {
                receipt.stage=db.backups_dir().join(format!(".pre-cloud-download-{}.tmp",uuid::Uuid::new_v4()));
                receipt.stage_identity=None;
                db.set_meta(&key,&serde_json::to_string(&receipt)?)?;
            }
        }
        if !recovered {
            write_verified_archive(db,&db.backups_dir(),"pre-cloud-download",&manifest,None,Some((&key,&receipt)))?;
        }
        let path=receipt.path.clone();
        verify_pre_download(db,&mut receipt,&path)?;
    }
    if snapshot_fingerprint(&local_snapshot(db)?)?!=receipt.fingerprint {return Err(AppError::revision_mismatch("Thư viện đổi trong khi sao lưu. Hãy đối chiếu lại."));}
    let mut conn=db.conn.lock().unwrap();let tx=conn.transaction()?;
    tx.execute("INSERT OR IGNORE INTO local_backups(backup_id,kind,file_path,manifest_hash,created_at) VALUES(?1,'pre-cloud-download',?2,?3,?4)",
        params![receipt.backup_id,receipt.path.to_string_lossy(),receipt.manifest_hash,receipt.created_at])?;
    receipt.phase="verified".into();
    tx.execute("INSERT OR REPLACE INTO app_meta(key,value) VALUES(?1,?2)",params![active_key,serde_json::to_string(&receipt)?])?;
    tx.execute("DELETE FROM app_meta WHERE key=?1",[&key])?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod pre_download_tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn ag_12_legacy_merge_keeps_purged_tombstone_dates_and_does_not_count_it_as_restored() {
        let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();
        for revision in [None,Some(5)] {
            let id=uuid::Uuid::new_v4().to_string();let mut row=serde_json::json!({"skill_uuid":id,"display_name":"Deleted QA","slug":"deleted-qa","package_hash":null,"state":"purged","created_at":"2020-01-01T00:00:00Z","updated_at":"2021-01-01T00:00:00Z"});
            if let Some(revision)=revision {row["revision"]=revision.into();}
            let manifest=BackupManifest{schema_version:BACKUP_FORMAT_VERSION.into(),created_at:"2022-01-01T00:00:00Z".into(),groups:vec![],skills:vec![row],catalog_repos:None,package_hashes:vec![]};
            let (path,_)=write_backup(&db,&db.backups_dir(),"manual",&manifest).unwrap();let out=restore_local_backup(&db,path.to_str().unwrap(),"merge").unwrap();assert_eq!(out.ok_count,0);assert_eq!(out.skipped_count,1);
            let actual:(i64,String,String)=db.conn.lock().unwrap().query_row("SELECT revision,created_at,deleted_at FROM skills WHERE skill_uuid=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();assert_eq!(actual,(revision.unwrap_or(1),"2020-01-01T00:00:00Z".into(),"2021-01-01T00:00:00Z".into()));
        }
    }
    #[test]
    fn ag_21_legacy_receipt_requires_review_and_preserves_prior_archive() {
        let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();ensure_pre_download_backup(&db,"qa","old-review",None).unwrap();
        let key="pre_download_backup_qa";let mut old:PreDownloadBackup=serde_json::from_str(&db.get_meta(key).unwrap().unwrap()).unwrap();let bytes=fs::read(&old.path).unwrap();old.version=1;db.set_meta(key,&serde_json::to_string(&old).unwrap()).unwrap();
        {let mut c=db.conn.lock().unwrap();let tx=c.transaction().unwrap();assert!(consume_pre_download_backup(&tx,"qa").is_err());}
        assert!(ensure_pre_download_backup(&db,"qa","old-review",None).is_err());ensure_pre_download_backup(&db,"qa","new-review",None).unwrap();
        let new:PreDownloadBackup=serde_json::from_str(&db.get_meta(key).unwrap().unwrap()).unwrap();assert_eq!(new.version,2);assert_ne!(new.backup_id,old.backup_id);assert_eq!(fs::read(&old.path).unwrap(),bytes);assert!(db.get_meta(&format!("pre_download_backup_history_qa_{}",old.batch_id)).unwrap().is_some());
        {let mut c=db.conn.lock().unwrap();let tx=c.transaction().unwrap();consume_pre_download_backup(&tx,"qa").unwrap();tx.commit().unwrap();}
        ensure_pre_download_backup(&db,"qa","new-review",None).unwrap();let next:PreDownloadBackup=serde_json::from_str(&db.get_meta(key).unwrap().unwrap()).unwrap();assert_ne!(new.backup_id,next.backup_id);
    }
    #[test]
    fn verified_replacement_backup_keeps_its_identity_after_storage_move() {
        let temp=tempfile::tempdir().unwrap();let db=Database::open(&temp.path().join("library")).unwrap();
        ensure_pre_download_backup(&db,"qa","review",None).unwrap();
        let old:PreDownloadBackup=serde_json::from_str(&db.get_meta("pre_download_backup_qa").unwrap().unwrap()).unwrap();
        let destination=temp.path().join("moved");migrate_storage_root(&db,&destination.to_string_lossy()).unwrap();
        fs::remove_file(&old.path).unwrap();
        ensure_pre_download_backup(&db,"qa","review",None).unwrap();
        let moved:PreDownloadBackup=serde_json::from_str(&db.get_meta("pre_download_backup_qa").unwrap().unwrap()).unwrap();
        assert!(moved.path.starts_with(destination.canonicalize().unwrap()));assert_eq!(moved.backup_id,old.backup_id);assert_eq!(moved.digest,old.digest);
        assert_eq!(db.conn.lock().unwrap().query_row("SELECT count(*) FROM local_backups",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    }

    #[test]
    fn backup_retry_and_restart_reuse_the_exact_verified_archive() {
        let temp=tempfile::tempdir().unwrap();let db=Database::open(&temp.path().join("library")).unwrap();
        crate::services::library::save_group(&db,None,"Nhóm cần bảo vệ",None,None).unwrap();
        ensure_pre_download_backup(&db,"qa","review",None).unwrap();
        let key="pre_download_backup_qa";
        let mut receipt:PreDownloadBackup=serde_json::from_str(&db.get_meta(key).unwrap().unwrap()).unwrap();
        let original=receipt.digest.clone();let original_path=receipt.path.clone();
        ensure_pre_download_backup(&db,"qa","review",None).unwrap();
        assert_eq!(db.conn.lock().unwrap().query_row("SELECT count(*) FROM local_backups",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        // Crash after completed ZIP, before publication/registration/verified receipt.
        fs::rename(&receipt.path,&receipt.stage).unwrap();let m=fs::metadata(&receipt.stage).unwrap();
        receipt.phase="prepared".into();receipt.stage_identity=Some((m.dev(),m.ino()));receipt.digest=None;receipt.size=None;
        db.conn.lock().unwrap().execute("DELETE FROM local_backups",[]).unwrap();db.set_meta(key,&serde_json::to_string(&receipt).unwrap()).unwrap();
        drop(db);let db=Database::open(&temp.path().join("library")).unwrap();
        ensure_pre_download_backup(&db,"qa","review",None).unwrap();
        let receipt:PreDownloadBackup=serde_json::from_str(&db.get_meta(key).unwrap().unwrap()).unwrap();
        assert_eq!(receipt.digest,original);assert_eq!(receipt.path,original_path);assert_eq!(receipt.phase,"verified");
        assert_eq!(db.conn.lock().unwrap().query_row("SELECT count(*) FROM local_backups",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    }

    #[test]
    fn backup_changed_snapshot_and_tampered_or_missing_zip_fail_closed() {
        let temp=tempfile::tempdir().unwrap();let db=Database::open(&temp.path().join("library")).unwrap();
        let group=crate::services::library::save_group(&db,None,"Trước thay thế",None,None).unwrap();
        ensure_pre_download_backup(&db,"qa","review",None).unwrap();
        let receipt:PreDownloadBackup=serde_json::from_str(&db.get_meta("pre_download_backup_qa").unwrap().unwrap()).unwrap();
        db.conn.lock().unwrap().execute("UPDATE groups SET name='Đã đổi' WHERE group_uuid=?1",[&group.group_uuid]).unwrap();
        {let mut conn=db.conn.lock().unwrap();let tx=conn.transaction().unwrap();assert!(consume_pre_download_backup(&tx,"qa").is_err());}
        db.conn.lock().unwrap().execute("UPDATE groups SET name='Trước thay thế' WHERE group_uuid=?1",[&group.group_uuid]).unwrap();
        fs::write(&receipt.path,b"tampered").unwrap();assert!(ensure_pre_download_backup(&db,"qa","review",None).is_err());
        assert_eq!(fs::read(&receipt.path).unwrap(),b"tampered");
        fs::remove_file(&receipt.path).unwrap();assert!(ensure_pre_download_backup(&db,"qa","review",None).is_err());
        assert_eq!(db.conn.lock().unwrap().query_row("SELECT count(*) FROM local_backups",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    }

    #[test]
    fn recorded_partial_backup_can_be_rebuilt_without_deleting_unknown_files() {
        let temp=tempfile::tempdir().unwrap();let db=Database::open(&temp.path().join("library")).unwrap();
        ensure_pre_download_backup(&db,"qa","review",None).unwrap();let key="pre_download_backup_qa";
        let mut receipt:PreDownloadBackup=serde_json::from_str(&db.get_meta(key).unwrap().unwrap()).unwrap();
        fs::remove_file(&receipt.path).unwrap();db.conn.lock().unwrap().execute("DELETE FROM local_backups",[]).unwrap();
        fs::write(&receipt.stage,b"partial").unwrap();let m=fs::metadata(&receipt.stage).unwrap();
        receipt.phase="prepared".into();receipt.stage_identity=Some((m.dev(),m.ino()));receipt.digest=None;receipt.size=None;
        db.set_meta(key,&serde_json::to_string(&receipt).unwrap()).unwrap();
        ensure_pre_download_backup(&db,"qa","review",None).unwrap();assert!(receipt.path.is_file());
        let mut receipt:PreDownloadBackup=serde_json::from_str(&db.get_meta(key).unwrap().unwrap()).unwrap();
        fs::remove_file(&receipt.path).unwrap();db.conn.lock().unwrap().execute("DELETE FROM local_backups",[]).unwrap();
        let unknown=receipt.stage.clone();fs::write(&unknown,b"do not delete").unwrap();
        receipt.phase="prepared".into();receipt.stage_identity=None;receipt.digest=None;receipt.size=None;
        db.set_meta(key,&serde_json::to_string(&receipt).unwrap()).unwrap();ensure_pre_download_backup(&db,"qa","review",None).unwrap();
        assert_eq!(fs::read(unknown).unwrap(),b"do not delete");
    }
}

pub(super) fn local_snapshot(db: &Database) -> AppResult<BackupManifest> {
    let conn=db.conn.lock().unwrap();
    local_snapshot_conn(&conn)
}

fn local_snapshot_conn(conn:&rusqlite::Connection) -> AppResult<BackupManifest> {
    let (groups, skills, repos, pkg_hashes) = {
        let mut g_stmt = conn.prepare(
            "SELECT group_uuid, name, normalized_name, sort_order, is_system, revision, updated_at,deleted_at
             FROM groups",
        )?;
        let groups: Vec<serde_json::Value> = g_stmt
            .query_map([], |r| {
                Ok(serde_json::json!({
                    "group_uuid": r.get::<_, String>(0)?,
                    "name": r.get::<_, String>(1)?,
                    "normalized_name": r.get::<_, String>(2)?,
                    "sort_order": r.get::<_, i64>(3)?,
                    "is_system": r.get::<_, i64>(4)?,
                    "revision": r.get::<_, i64>(5)?,
                    "updated_at": r.get::<_, String>(6)?,
                    "deleted_at":r.get::<_,Option<String>>(7)?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut s_stmt = conn.prepare(
            "SELECT skill_uuid, display_name, description_override, group_uuid, slug, package_hash, source_json, revision, state, created_at, updated_at, deleted_at
             FROM skills WHERE state IN ('active','trash','purged')",
        )?;
        let mut hash_set: HashSet<String> = HashSet::new();
        let skills: Vec<serde_json::Value> = s_stmt
            .query_map([], |r| {
                let h: Option<String> = r.get(5)?;
                if let Some(ref hs) = h {
                    hash_set.insert(hs.clone());
                }
                Ok(serde_json::json!({
                    "skill_uuid": r.get::<_, String>(0)?,
                    "display_name": r.get::<_, String>(1)?,
                    "description_override": r.get::<_, Option<String>>(2)?,
                    "group_uuid": r.get::<_, String>(3)?,
                    "slug": r.get::<_, String>(4)?,
                    "package_hash": h,
                    "source_json": r.get::<_, Option<String>>(6)?,
                    "revision": r.get::<_, i64>(7)?,
                    "state": r.get::<_, String>(8)?,
                    "created_at": r.get::<_, String>(9)?,
                    "updated_at": r.get::<_, String>(10)?,
                    "deleted_at": r.get::<_, Option<String>>(11)?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut r_stmt =
            conn.prepare("SELECT repo_id, canonical_repo, enabled, deleted_at FROM catalog_repos")?;
        let repos: Vec<serde_json::Value> = r_stmt
            .query_map([], |r| {
                Ok(serde_json::json!({
                    "repo_id": r.get::<_, String>(0)?,
                    "canonical_repo": r.get::<_, String>(1)?,
                    "enabled": r.get::<_, i64>(2)?,
                    "deleted_at": r.get::<_, Option<String>>(3)?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        (
            groups,
            skills,
            repos,
            hash_set.into_iter().collect::<Vec<_>>(),
        )
    };

    let manifest = BackupManifest {
        schema_version: BACKUP_FORMAT_VERSION.into(),
        created_at: Utc::now().to_rfc3339(),
        groups,
        skills,
        catalog_repos: Some(repos),
        package_hashes: pkg_hashes.clone(),
    };
    Ok(manifest)
}

pub(super) fn consume_pre_download_backup(tx:&rusqlite::Transaction<'_>,store:&str) -> AppResult<()> {
    let key=format!("pre_download_backup_{store}");
    let raw:String=tx.query_row("SELECT value FROM app_meta WHERE key=?1",[&key],|r|r.get(0))?;
    let receipt:PreDownloadBackup=serde_json::from_str(&raw)?;
    if receipt.version!=2 || receipt.phase!="verified" || receipt.fingerprint!=snapshot_fingerprint(&local_snapshot_conn(tx)?)? {
        return Err(AppError::revision_mismatch("Snapshot thay thế không còn được ZIP đã xác minh bảo vệ."));
    }
    tx.execute("UPDATE app_meta SET value=json_set(value,'$.phase','consumed') WHERE key=?1",[key])?;
    Ok(())
}

// Only read registered archives. Extract with exactly the same limits and validation as Restore.
pub(super) enum Repair {
    Restored,
    Missing,
    Unverified(AppError),
}

pub(super) fn repair_from_backup(db: &Database, hash: &str) -> AppResult<Repair> {
    let paths = {
        let conn = db.conn.lock().unwrap();
        let mut stmt =
            conn.prepare("SELECT file_path,manifest_hash FROM local_backups ORDER BY created_at DESC")?;
        let paths = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        paths
    };
    let mut result = Repair::Missing;
    for (name, expected) in paths {
        let path = Path::new(&name);
        let dir = tempfile::tempdir_in(db.root_path().join("staging"))?;
        // A bad candidate must not hide older copies. Only reads are recoverable here.
        let candidate = (|| -> AppResult<bool> {
            db.check_backup_path(path)?;
            if !path.try_exists()? {
                return Ok(false);
            }
            let mut archive = ZipArchive::new(db.archive_file(path, false)?)
                .map_err(|_| AppError::validation("Không xác minh được ZIP cục bộ."))?;
            let mut raw = Vec::new();
            archive
                .by_name("manifest.json")
                .map_err(|_| AppError::validation("Thiếu manifest."))?
                .take(MAX_PACKAGE_BYTES + 1)
                .read_to_end(&mut raw)?;
            use sha2::{Digest, Sha256};
            if raw.len() as u64 > MAX_PACKAGE_BYTES || hex::encode(Sha256::digest(&raw)) != expected {
                return Err(AppError::validation("Manifest sao lưu không còn nguyên vẹn."));
            }
            let manifest: BackupManifest = serde_json::from_slice(&raw)?;
            if !manifest.package_hashes.iter().any(|h| h == hash) {
                return Ok(false);
            }
            let (_, packages) = inspect_backup_archive(archive, dir.path())?;
            if !packages.contains_key(hash) {
                return Err(AppError::validation("Bản sao đã thay đổi."));
            }
            Ok(true)
        })();
        match candidate {
            Ok(false) => continue,
            Err(e) => {
                result = Repair::Unverified(e);
                continue;
            }
            Ok(true) => {}
        }
        let stored = db
            .cas()?
            .store_package(&dir.path().join("packages").join(hash), false)?;
        if stored.package_hash != hash {
            return Err(AppError::validation("Gói phục hồi không đúng hash."));
        }
        super::library::store_package_metadata_tx(&db.conn.lock().unwrap(), &stored)?;
        return Ok(Repair::Restored);
    }
    Ok(result)
}

pub(crate) fn archive_conflicts(
    db: &Database,
    sub: &str,
    epoch: i64,
    unavailable: &HashSet<String>,
) -> AppResult<()> {
    let snapshots = {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT backup_id,display_name,package_hash,metadata_snapshot_json FROM conflict_backups WHERE store_uuid=?1 AND dataset_epoch=?2 AND entity_type IN ('skill','skill_metadata') AND package_hash IS NOT NULL ORDER BY backup_id")?;
        let rows = stmt
            .query_map(params![sub, epoch], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    if snapshots.is_empty() {
        return Ok(());
    }
    let mut hashes = HashSet::new();
    let mut skills = Vec::new();
    for (id, name, hash, json) in snapshots {
        if unavailable.contains(&hash) {
            continue;
        }
        let snap: serde_json::Value = serde_json::from_str(&json)?;
        let pkg = inspect_package_dir(&db.cas()?.package_dir(&hash), false)?;
        if pkg.package_hash != hash {
            return Err(AppError::validation(
                "Bản sao xung đột không còn nguyên vẹn.",
            ));
        }
        let parsed = pkg
            .parsed
            .ok_or_else(|| AppError::validation("Bản sao thiếu SKILL.md hợp lệ."))?;
        skills.push(serde_json::json!({"state":"active","skill_uuid":id,"display_name":name,"slug":parsed.name,"package_hash":hash,
          "description_override":snap["description_override"],"source_json":snap.get("source").filter(|v|!v.is_null()).map(|v|v.to_string())}));
        hashes.insert(hash);
    }
    if skills.is_empty() {
        return Ok(());
    }
    let manifest = BackupManifest {
        schema_version: BACKUP_FORMAT_VERSION.into(),
        created_at: Utc::now().to_rfc3339(),
        groups: vec![],
        skills,
        catalog_repos: None,
        package_hashes: hashes.into_iter().collect(),
    };
    // A previous attempt may have finished the local archive before the reset failed.
    let key = format!("conflict_archive_{sub}_{epoch}");
    if let Some(path) = db.get_meta(&key)? {
        let temp = tempfile::tempdir_in(db.root_path().join("staging"))?;
        db.check_backup_path(Path::new(&path))?;
        if let Ok((previous, _)) = inspect_backup(db, Path::new(&path), temp.path()) {
            if previous.skills == manifest.skills {
                return Ok(());
            }
        }
    }
    let (path, _) = write_backup(db, &db.backups_dir(), "conflicts", &manifest)?;
    db.set_meta(&key, &path.to_string_lossy())?;
    Ok(())
}

pub(super) fn write_backup(
    db: &Database,
    dest_dir: &Path,
    kind: &str,
    manifest: &BackupManifest,
) -> AppResult<(PathBuf, String)> {
    ensure_output_directory(db, dest_dir)?;
    write_verified_archive(db, dest_dir, kind, manifest, None, None)
}

fn write_verified_archive(
    db: &Database,
    dest_dir: &Path,
    kind: &str,
    manifest: &BackupManifest,
    session: Option<&str>,
    prepared: Option<(&str,&PreDownloadBackup)>,
) -> AppResult<(PathBuf, String)> {
    let cas = db.cas()?;
    db.check_backup_path(dest_dir)?;
    let pkg_hashes = &manifest.package_hashes;
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    let manifest_hash = {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(&manifest_bytes))
    };

    let filename = format!(
        "skill-manager-{}-{}.zip",
        kind,
        Utc::now().format("%Y%m%d-%H%M%S")
    );
    let mut final_path = unique_non_overwrite_path(dest_dir, &filename);
    // A missing ZIP still owns its name. A new backup in the same second
    // must not occupy that path or make two registrations point at one file.
    let reserved = {
        let conn = db.conn.lock().unwrap();
        let mut reserved = crate::core::db::backup_records(&conn, PRIOR_ABSENCES)?;
        let required = missing_backup_records(&conn)?;
        if !required.is_empty() {
            // Even a provisional absence still owns its registered ZIP name.
            reserved.extend(managed_backups(&conn, &db.root_path(), &db.root_path().canonicalize()?)?);
        }
        reserved.extend(required);
        reserved
    };
    if !reserved.is_empty() {
        let root = db.root_path().canonicalize()?;
        let target = crate::core::fs_atomic::canonicalize_best_effort(&final_path);
        if reserved.values().any(|item| root.join(&item.relative) == target) {
            final_path = dest_dir.join(format!(
                "{}-{}.zip", filename.trim_end_matches(".zip"), uuid::Uuid::new_v4()
            ));
        }
    }
    let stage_id = session
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if let Some((_,receipt))=prepared {final_path=receipt.path.clone();}
    let stage_path = prepared.map(|(_,r)|r.stage.clone()).unwrap_or_else(||dest_dir.join(format!(".backup-{stage_id}.tmp")));
    let verify = session.is_some() || kind.starts_with("conflict") || prepared.is_some();

    if verify {
        let mut bytes = manifest_bytes.len() as u64;
        for hash in pkg_hashes {
            bytes = bytes.saturating_add(inspect_package_dir(&cas.package_dir(hash), false)?.total_bytes);
        }
        check_disk_headroom(dest_dir, bytes.saturating_mul(2))?;
    }
    use std::os::unix::fs::MetadataExt;
    let file = db.archive_file(&stage_path, true)?;
    let meta = file.metadata()?;
    if let Some((key,receipt))=prepared {
        let mut receipt=receipt.clone();receipt.stage_identity=Some((meta.dev(),meta.ino()));
        db.set_meta(key,&serde_json::to_string(&receipt)?)?;
    }
    if let Some(id) = session {
        let registered = db.conn.lock().unwrap().execute(
            "UPDATE op_journal SET payload_json=json_set(payload_json,'$.backup_temp',?2,'$.temp_dev',?3,'$.temp_ino',?4)
             WHERE operation_uuid=?1 AND op_type='import_commit' AND status='running'",
            params![id, stage_path.to_string_lossy(),meta.dev(),meta.ino()],
        );
        if !matches!(registered, Ok(1)) {
            db.remove_import_temp(&stage_path, meta.dev(), meta.ino())?;
            registered?;
            return Err(AppError::validation("Phiên nhập đã kết thúc."));
        }
    }
    let write_res = (|| -> AppResult<()> {
        let mut zip = ZipWriter::new(&file);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        zip.start_file("manifest.json", opts)
            .map_err(|e| AppError::internal(e.to_string()))?;
        zip.write_all(&manifest_bytes)?;

        let mut total_bytes: u64 = manifest_bytes.len() as u64;
        let mut file_count: usize = 1;

        for hash in pkg_hashes {
            let pkg_dir = cas.package_dir(hash);
            if !pkg_dir.is_dir() || inspect_package_dir(&pkg_dir, false)?.package_hash != *hash {
                return Err(AppError::validation("Thiếu gói hoặc sai mã băm trong thư viện."));
            }
            for entry in WalkDir::new(&pkg_dir).follow_links(false) {
                let entry = entry.map_err(|e| AppError::internal(e.to_string()))?;
                if !entry.file_type().is_file() {
                    continue;
                }
                file_count += 1;
                if file_count > MAX_BACKUP_FILES {
                    return Err(AppError::validation(
                        "Thư viện vượt giới hạn 100.000 tệp cho một gói sao lưu. Hãy xuất theo từng nhóm Skill.",
                    ));
                }
                let data = fs::read(entry.path())?;
                total_bytes = total_bytes.saturating_add(data.len() as u64);
                if total_bytes > MAX_BACKUP_BYTES {
                    return Err(AppError::validation(
                        "Thư viện vượt giới hạn 2 GiB cho một gói sao lưu. Hãy xuất theo từng nhóm Skill.",
                    ));
                }
                let rel = entry.path().strip_prefix(&pkg_dir).unwrap();
                let rel_str = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                zip.start_file(
                    format!("packages/{}/{}", hash, rel_str),
                    opts.unix_permissions(archive_mode(entry.path())?),
                )
                .map_err(|e| AppError::internal(e.to_string()))?;
                zip.write_all(&data)?;
            }
        }
        zip.finish()
            .map_err(|e| AppError::internal(e.to_string()))?
            .sync_all()?;
        if verify {
            let mut staging = db.root_path().join("staging");
            if let Some(id) = session {
                staging.push(format!("import-{id}"));
            }
            let check = tempfile::tempdir_in(staging)?;
            db.check_archive_file(&stage_path, &meta)?;
            let (read_back, _) = inspect_backup(db, &stage_path, check.path())?;
            if serde_json::to_vec_pretty(&read_back)? != manifest_bytes {
                return Err(AppError::validation("Bản sao không khớp sau khi ghi."));
            }
        }
        if session.is_some() {
            let check = |path: &Path| db.check_archive_file(path, &meta);
            #[cfg(target_os = "macos")]
            let published = rename_archive(db, &stage_path, &final_path, &meta)?;
            #[cfg(not(target_os = "macos"))]
            let published = {
                check(&stage_path)?;
                db.check_backup_path(&final_path)?;
                fs::hard_link(&stage_path, &final_path)
            };
            match published {
                Ok(()) => check(&final_path)?,
                Err(e) if unsupported_operation(&e) => {
                    // Leave the temporary name to identity-checked session cleanup.
                    copy_archive_exclusive(&stage_path, &final_path)?;
                    check(&stage_path)?;
                    if file_digest(&stage_path)? != file_digest(&final_path)? {
                        return Err(AppError::validation("Bản sao lưu đã thay đổi."));
                    }
                }
                Err(e) => return Err(e.into()),
            }
        } else {
            publish_archive(db, &stage_path, &final_path, &meta)?;
        }
        Ok(())
    })();

    if let Err(e) = write_res {
        if session.is_none() && db.check_archive_file(&stage_path, &meta).is_ok() {
            let _ = fs::remove_file(&stage_path);
        }
        return Err(e);
    }

    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO local_backups (backup_id, kind, file_path, manifest_hash, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                prepared.map(|(_,r)|r.backup_id.clone()).unwrap_or_else(||uuid::Uuid::new_v4().to_string()),
                kind,
                final_path.to_string_lossy(),
                manifest_hash,
                Utc::now().to_rfc3339()
            ],
        )
        .map_err(|e| {
            AppError::internal(format!(
                "Đã ghi bản sao tại {} nhưng không thể lưu thông tin sao lưu: {}",
                final_path.display(),
                e
            ))
        })?;
    }

    Ok((final_path, manifest_hash))
}

/// Shared read-only validation for restore, recovery and conflict archives.
fn inspect_backup(
    db: &Database,
    zip_path: &Path,
    stage_dir: &Path,
) -> AppResult<(
    BackupManifest,
    HashMap<String, crate::core::cas::InspectedPackage>,
)> {
    let file = db.archive_file(zip_path, false)?;
    let archive = ZipArchive::new(file)
        .map_err(|_| AppError::validation("Tệp sao lưu không phải gói ZIP hợp lệ."))?;
    inspect_backup_archive(archive, stage_dir)
}

fn inspect_backup_archive(
    mut archive: ZipArchive<fs::File>,
    stage_dir: &Path,
) -> AppResult<(BackupManifest, HashMap<String, crate::core::cas::InspectedPackage>)> {
    let manifest_text = {
        if archive.len() > MAX_BACKUP_FILES {
            return Err(AppError::validation("Bản sao lưu có quá nhiều tệp."));
        }
        let mfile = archive
            .by_name("manifest.json")
            .map_err(|_| AppError::validation("Gói sao lưu thiếu manifest.json hợp lệ."))?;
        let mut s = String::new();
        mfile.take(MAX_PACKAGE_BYTES + 1).read_to_string(&mut s)?;
        if s.len() as u64 > MAX_PACKAGE_BYTES {
            return Err(AppError::validation("Manifest vượt giới hạn."));
        }
        s
    };
    let manifest: BackupManifest = serde_json::from_str(&manifest_text).map_err(|_| {
        AppError::validation("Nội dung manifest.json trong gói sao lưu không hợp lệ.")
    })?;
    if manifest.schema_version != BACKUP_FORMAT_VERSION {
        return Err(AppError::validation(format!(
            "Phiên bản sao lưu '{}' không được hỗ trợ.",
            manifest.schema_version
        )));
    }

    // Extract packages safely into staging
    let mut total_bytes = manifest_text.len() as u64;
    let mut ids = HashSet::new();
    for sk in &manifest.skills {
        let id = sk["skill_uuid"].as_str().unwrap_or("");
        let state = sk["state"].as_str().unwrap_or(
            if sk.get("state").is_none()
                && manifest.groups.is_empty()
                && manifest.catalog_repos.is_none()
            {
                "active"
            } else {
                ""
            },
        );
        if id.is_empty()
            || !ids.insert(id)
            || !matches!(state, "active" | "trash" | "purged")
            || (state != "purged"
                && !sk["package_hash"]
                    .as_str()
                    .is_some_and(|h| manifest.package_hashes.iter().any(|x| x == h)))
            || (state == "purged" && !sk["package_hash"].is_null())
        {
            return Err(AppError::validation(
                "Dữ liệu Skill trong bản sao không hợp lệ.",
            ));
        }
        crate::core::validation::validate_display_name(sk["display_name"].as_str().unwrap_or(""))?;
        crate::core::validation::validate_slug(sk["slug"].as_str().unwrap_or(""))?;
        if let Some(desc) = sk["description_override"].as_str() {
            crate::core::validation::validate_description_override(desc)?;
        }
        if let Some(source) = sk["source_json"].as_str() {
            let source: crate::core::models::SkillSource = serde_json::from_str(source)?;
            if source.provider == "GitHub" {
                super::marketplace::validate_repo(&source.repo)?;
            }
        }
    }
    let mut groups = HashSet::new();
    for g in &manifest.groups {
        let id = g["group_uuid"].as_str().unwrap_or("");
        if id.is_empty() || !groups.insert(id) {
            return Err(AppError::validation("Mã nhóm trống hoặc trùng."));
        }
        crate::core::validation::validate_short_entity_name(
            g["name"].as_str().unwrap_or(""),
            "Tên nhóm",
        )?;
    }
    let mut seen = HashSet::new();
    let mut sizes = HashMap::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|_| AppError::validation("Lỗi đọc gói sao lưu."))?;
        let name = entry.name().to_string();
        if entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000)
            || !seen.insert(normalize_key(&name))
        {
            return Err(AppError::validation(
                "Bản sao lưu chứa liên kết hoặc đường dẫn trùng.",
            ));
        }
        if !name.starts_with("packages/") || entry.is_dir() {
            continue;
        }
        let clean = sanitize_relative_path(&name)?;
        let out_p = stage_dir.join(&clean);
        if let Some(parent) = out_p.parent() {
            fs::create_dir_all(parent)?;
        }
        let hash = clean.split('/').nth(1).unwrap_or("");
        if clean.split('/').count() > MAX_PACKAGE_DEPTH + 2
            || hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(AppError::validation("Đường dẫn gói không hợp lệ."));
        }
        let (bytes, count) = sizes.entry(hash.to_owned()).or_insert((0u64, 0usize));
        *count += 1;
        let limit = (MAX_PACKAGE_BYTES - *bytes).min(MAX_BACKUP_BYTES - total_bytes);
        if *count > MAX_PACKAGE_FILES || entry.size() > limit {
            return Err(AppError::validation("Gói vượt giới hạn giải nén."));
        }
        check_disk_headroom(&stage_dir, entry.size())?;
        let mut out = fs::File::create_new(&out_p)?;
        let n = std::io::copy(&mut (&mut entry).take(limit + 1), &mut out)?;
        if n > limit {
            return Err(AppError::validation("Gói vượt giới hạn giải nén."));
        }
        restore_mode(&out, entry.unix_mode())?;
        *bytes += n;
        total_bytes += n;
    }

    let mut inspected_by_hash = HashMap::new();
    for hash in &manifest.package_hashes {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::validation("Hash không hợp lệ."));
        }
        if inspected_by_hash.contains_key(hash) {
            continue;
        }
        let pkg_src = stage_dir.join("packages").join(hash);
        if !pkg_src.is_dir() {
            return Err(AppError::validation("Thiếu gói trong bản sao lưu."));
        }
        if pkg_src.is_dir() {
            let stored = crate::core::cas::inspect_package_dir(&pkg_src, false)?;
            if stored.validation_error.is_some() || !stored.safety_reasons.is_empty() {
                return Err(AppError::validation(
                    "Bản sao chứa gói không hợp lệ hoặc nhạy cảm.",
                ));
            }
            if &stored.package_hash != hash {
                return Err(AppError::validation(format!(
                    "Checksum gói {} không khớp bản sao lưu.",
                    hash
                )));
            }
            inspected_by_hash.insert(hash.clone(), stored);
        }
    }

    for sk in &manifest.skills {
        if let Some(h) = sk["package_hash"].as_str() {
            if inspected_by_hash
                .get(h)
                .and_then(|pkg| pkg.parsed.as_ref())
                .map(|v| v.name.as_str())
                != sk["slug"].as_str()
            {
                return Err(AppError::validation("Tên gói không khớp bản sao."));
            }
        }
    }

    Ok((manifest, inspected_by_hash))
}

/// Restores a local backup ZIP in 'merge' or 'replace' mode (§5.4, AC32, AC98).
/// Never modifies Agent installations on disk; pauses sync after destructive replace.
pub fn restore_local_backup(
    db: &Database,
    backup_zip_path: &str,
    mode: &str, // merge | replace
) -> AppResult<OperationSummaryDto> {
    super::linked_sources::require_settled_journal(db)?;
    if !matches!(mode,"merge"|"replace"){return Err(AppError::validation("Chế độ khôi phục không hợp lệ."));}
    let zip_path = expand_user_path(backup_zip_path)?;
    db.check_backup_path(&zip_path)?;
    if !zip_path.is_file() {
        return Err(AppError::not_found("Không tìm thấy tệp sao lưu đã chọn."));
    }

    let stage_dir = db
        .root_path()
        .join("staging")
        .join(format!("restore-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&stage_dir)?;

    let res = (|| -> AppResult<OperationSummaryDto> {
        let (manifest, inspected_by_hash) = inspect_backup(db, &zip_path, &stage_dir)?;
        let cas = db.cas()?;
        let now = Utc::now().to_rfc3339();
        if mode=="replace" {
            let hashes={
                let conn=db.conn.lock().unwrap();
                let mut stmt=conn.prepare("SELECT DISTINCT package_hash FROM skills WHERE package_hash IS NOT NULL")?;
                let list=stmt.query_map([],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
                list
            };
            let damaged=hashes.iter().any(|h|!matches!(inspect_package_dir(&cas.package_dir(h),false),Ok(pkg) if pkg.package_hash==*h));
            let dirty:bool=db.conn.lock().unwrap().query_row("SELECT EXISTS(SELECT 1 FROM editor_drafts WHERE dirty=1)",[],|r|r.get(0))?;
            if damaged || dirty {
                // Preserve the exact database, drafts and remaining package bytes, including damaged files.
                let root=db.root_path();
                db.ensure_backups_dir()?;
                let recovery=tempfile::tempdir_in(db.backups_dir())?;
                let mut bytes=0u64;
                for e in WalkDir::new(root.join("packages")) {
                    let e=e.map_err(|e|AppError::internal(e.to_string()))?;
                    if e.file_type().is_file(){bytes=bytes.saturating_add(e.metadata()?.len());}
                }
                check_disk_headroom(&root,bytes+fs::metadata(root.join("skill_manager.db"))?.len())?;
                db.conn.lock().unwrap().execute("VACUUM INTO ?1",params![recovery.path().join("skill_manager.db").to_string_lossy()])?;
                copy_dir_safe(&root.join("packages"),&recovery.path().join("packages"),MAX_BACKUP_BYTES,MAX_BACKUP_FILES,MAX_PACKAGE_DEPTH+4)?;
                crate::core::fs_atomic::atomic_publish_no_replace(recovery.path(),&db.backups_dir().join(format!("pre-restore-recovery-{}",uuid::Uuid::new_v4())))?;
            } else {
                create_local_backup(db,&db.backups_dir().to_string_lossy(),"pre-restore")?;
            }
        }
        for hash in inspected_by_hash.keys(){cas.store_package(&stage_dir.join("packages").join(hash),false)?;}
        let mut restored_skills = 0usize;
        let mut skipped = 0usize;

        {
            let mut conn = db.conn.lock().unwrap();
            let tx = conn.transaction()?;

            if mode == "replace" && manifest.catalog_repos.is_some() {
                tx.execute("UPDATE catalog_repos SET enabled=0, deleted_at=?1 WHERE deleted_at IS NULL", params![now])?;
            }
            for repo in manifest.catalog_repos.iter().flatten() {
                let canonical = repo["canonical_repo"].as_str().ok_or_else(|| AppError::validation("Thiếu tên kho."))?;
                let id = repo["repo_id"].as_str().ok_or_else(|| AppError::validation("Thiếu mã kho."))?;
                let enabled = repo["enabled"].as_bool()
                    .unwrap_or_else(|| repo["enabled"].as_i64().unwrap_or(1) != 0);
                crate::services::marketplace::restore_repo(
                    &tx, id, canonical, enabled, repo["deleted_at"].as_str(), mode == "merge",
                )?;
            }
            for stored in inspected_by_hash.values() {
                store_package_metadata_tx(&tx, stored)?;
            }

            let previous_skills:std::collections::HashMap<String,(i64,String)>={
                let mut stmt=tx.prepare("SELECT skill_uuid,revision,created_at FROM skills")?;
                let rows=stmt.query_map([],|r|Ok((r.get(0)?,(r.get(1)?,r.get(2)?))))?.collect::<Result<_,_>>()?;rows
            };
            let mut owners = Vec::new();
            if mode == "replace" {
                let mut stmt=tx.prepare("SELECT physical_key,owner_skill_uuid FROM physical_installations WHERE owner_skill_uuid IS NOT NULL")?;
                owners=stmt.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<Result<Vec<_>,_>>()?;
                drop(stmt);
                tx.execute("DELETE FROM skills_fts", [])?;
                tx.execute(
                    "UPDATE physical_installations SET owner_skill_uuid = NULL",
                    [],
                )?;
                tx.execute("DELETE FROM app_meta WHERE key GLOB 'download_exclusions_*' OR key GLOB 'publishing_*'",[])?;
                tx.execute("DELETE FROM editor_drafts", [])?;
                tx.execute("UPDATE skills SET state='purged',package_hash=NULL,group_uuid=?1,deleted_at=COALESCE(deleted_at,?2),updated_at=?2,revision=revision+1",params![UNGROUPED_UUID,now])?;
                tx.execute("UPDATE groups SET deleted_at=COALESCE(deleted_at,?1),updated_at=?1 WHERE is_system=0",params![now])?;
                // Pause sync after destructive local replace (§17.4, AC98)
                tx.execute("UPDATE sync_stores SET paused=1,enabled=0,base_manifest_json=NULL,base_revision_id=NULL,dirty_pending=0", [])?;
            }

            for g in &manifest.groups {
                let guuid = g["group_uuid"].as_str().unwrap_or(UNGROUPED_UUID);
                let gname = g["name"].as_str().unwrap_or(UNGROUPED_NAME);
                let mut name=gname.to_string();
                let mut n=1;
                while g["deleted_at"].is_null() && guuid!=UNGROUPED_UUID && tx.query_row("SELECT EXISTS(SELECT 1 FROM groups WHERE normalized_name=?1 AND group_uuid<>?2 AND deleted_at IS NULL)",params![normalize_key(&name),guuid],|r|r.get::<_,bool>(0))? {
                    n+=1;
                    let suffix=format!(" ({n})");
                    name=gname.chars().take(80-suffix.len()).collect::<String>()+&suffix;
                }
                let gname=&name;
                let gnorm = normalize_key(gname);
                let order = g["sort_order"].as_i64().unwrap_or(1);
                let is_sys = 0;
                if guuid == UNGROUPED_UUID {
                    continue;
                }
                tx.execute(
                    "INSERT INTO groups (group_uuid, name, normalized_name, sort_order, is_system, revision, updated_at,deleted_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6,?7)
                     ON CONFLICT(group_uuid) DO UPDATE SET name=excluded.name,normalized_name=excluded.normalized_name,
                     sort_order=excluded.sort_order,updated_at=excluded.updated_at,deleted_at=excluded.deleted_at,revision=groups.revision+1
                     WHERE ?8='replace' AND groups.is_system=0",
                    params![guuid,gname,gnorm,order,is_sys,now,g["deleted_at"].as_str(),mode],
                )?;
            }

            for sk in &manifest.skills {
                let suuid = sk["skill_uuid"].as_str().unwrap_or("");
                let dname = sk["display_name"].as_str().unwrap_or("Skill");
                let doverride = sk["description_override"].as_str();
                let guuid = sk["group_uuid"].as_str().unwrap_or(UNGROUPED_UUID);
                let slug = sk["slug"].as_str().unwrap_or("");
                let phash = sk["package_hash"].as_str();
                let sjson = sk["source_json"].as_str();
                let state = sk["state"].as_str().unwrap_or("active");

                if suuid.is_empty() {
                    continue;
                }
                let grp_exists: i64 = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM groups WHERE group_uuid = ?1 AND deleted_at IS NULL)",
                    params![guuid],
                    |r| r.get(0),
                )?;
                let final_group = if grp_exists != 0 { guuid } else { UNGROUPED_UUID };

                let already: Option<String> = tx
                    .query_row(
                        "SELECT skill_uuid FROM skills WHERE skill_uuid = ?1",
                        params![suuid],
                        |r| r.get(0),
                    )
                    .optional()?;
                if state=="active" && !phash.is_some_and(|h| inspected_by_hash.contains_key(h)) {
                    return Err(AppError::validation("Bản sao thiếu gói của Skill đang dùng."));
                }
                let alternate;
                let suuid = if already.is_some() && mode == "merge" {
                    let same:bool=tx.query_row("SELECT package_hash IS ?1 AND state=?3 AND display_name=?4 AND group_uuid=?5 AND description_override IS ?6 AND source_json IS ?7 FROM skills WHERE skill_uuid=?2",params![phash,suuid,state,dname,final_group,doverride,sjson],|r|r.get(0))?;
                    if same || state=="purged" { skipped+=1; continue; }
                    alternate=uuid::Uuid::new_v4().to_string();
                    alternate.as_str()
                } else {suuid};

                let snapshot_revision=match sk.get("revision").filter(|v|!v.is_null()) {
                    Some(value)=>value.as_i64().filter(|r|*r>0).ok_or_else(||AppError::validation("Revision backup không hợp lệ."))?,
                    None=>1,
                };
                let revision=if let Some((old,_))=previous_skills.get(suuid) {
                    (*old).max(snapshot_revision).checked_add(1).ok_or_else(||AppError::validation("Revision vượt giới hạn."))?
                } else {snapshot_revision};
                let timestamp=|raw:&str| -> AppResult<String> {
                    chrono::DateTime::parse_from_rfc3339(raw).map_err(|_|AppError::validation("Timestamp backup không hợp lệ."))?;
                    Ok(raw.to_owned())
                };
                let created=timestamp(sk["created_at"].as_str().unwrap_or_else(||
                    previous_skills.get(suuid).map(|v|v.1.as_str()).unwrap_or(&manifest.created_at)))?;
                let deleted=if state=="active" {None} else if let Some(raw)=sk["deleted_at"].as_str() {Some(timestamp(raw)?)} else {
                    Some([sk["updated_at"].as_str(),sk["created_at"].as_str(),Some(manifest.created_at.as_str())]
                        .into_iter().flatten().find_map(|raw|timestamp(raw).ok())
                        .ok_or_else(||AppError::validation("Backup thiếu ngày cho trạng thái đã xóa."))?)
                };
                tx.execute(
                    "INSERT INTO skills (skill_uuid,display_name,description_override,group_uuid,slug,package_hash,source_json,revision,state,created_at,updated_at,deleted_at)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
                     ON CONFLICT(skill_uuid) DO UPDATE SET display_name=excluded.display_name,description_override=excluded.description_override,
                       group_uuid=excluded.group_uuid,slug=excluded.slug,package_hash=excluded.package_hash,source_json=excluded.source_json,
                       revision=excluded.revision,state=excluded.state,created_at=excluded.created_at,updated_at=excluded.updated_at,deleted_at=excluded.deleted_at",
                    params![suuid,dname,doverride,final_group,slug,phash,sjson,revision,state,created,now,deleted],
                )?;
                if state!="active" {tx.execute("DELETE FROM skills_fts WHERE skill_uuid=?1",[suuid])?;}

                if state == "active" {
                    if let Some(h) = phash {
                        if let Some(insp) = inspected_by_hash.get(h) {
                            let desc = doverride.unwrap_or_else(|| {
                                insp.parsed.as_ref().map(|p| p.description.as_str()).unwrap_or("")
                            });
                            Database::upsert_skill_fts(&tx, suuid, dname, desc, &insp.skill_md_text, true)?;
                        }
                    }
                }
                if state=="purged" {skipped+=1;} else {restored_skills+=1;}
            }
            for (key,owner) in owners {
                tx.execute("UPDATE physical_installations SET owner_skill_uuid=?1,integrity=CASE WHEN observed_hash=(SELECT package_hash FROM skills WHERE skill_uuid=?1) THEN 'same' WHEN integrity='same' THEN 'old' ELSE integrity END WHERE physical_key=?2 AND EXISTS(SELECT 1 FROM skills WHERE skill_uuid=?1 AND state!='purged')",params![owner,key])?;
            }

            tx.commit()?;
        }

        let warnings=super::catalog_cache::seed_warnings(&db.conn.lock().unwrap())?;
        let mut msg = format!(
            "Đã khôi phục {} Skill ({} bỏ qua). Không thay đổi bản cài Agent trên máy.",
            restored_skills, skipped
        );
        if !warnings.is_empty(){msg.push_str(" ");msg.push_str(super::catalog_cache::SEED_WARNING);}
        let _ = db.append_log("restore", "Kết quả khôi phục", &msg);

        Ok(OperationSummaryDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            title: "Kết quả khôi phục".into(),
            message: msg,
            ok_count: restored_skills,
            linked_count: 0,
            skipped_count: skipped,
            error_count: 0,
            cancelled: false,
            rows: Vec::new(),
            lines: {let mut lines=vec![
                format!("Chế độ: {}", if mode == "replace" { "Thay thế" } else { "Gộp dữ liệu" }),
                format!("Nguồn: {}", zip_path.display()),
            ];lines.extend(warnings);lines},
        })
    })();

    let _ = fs::remove_dir_all(&stage_dir);
    res
}

struct BackupMove {
    id: String,
    kind: String,
    original: String,
    relative: PathBuf,
    expected: String,
    digest: String,
}

fn file_digest(path: &Path) -> AppResult<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(hex::encode(hash.finalize()))
}

fn backup_moves(
    conn: &rusqlite::Connection,
    raw: &Path,
    source: &Path,
    missing: bool,
    provisional: &HashMap<String, crate::core::db::ManagedBackup>,
) -> AppResult<Vec<BackupMove>> {
    let mut moves = Vec::new();
    let mut required = missing_backup_records(conn)?;
    let previous = crate::core::db::backup_records(conn, PRIOR_ABSENCES)?;
    let unavailable = || AppError::validation(
        "Thiếu bản sao lưu còn được thư viện tham chiếu. Hãy kiểm tra kho nguồn.",
    );
    for (id, entry) in managed_backups(conn, raw, source)? {
        let path = Path::new(&entry.original);
        if path.parent().is_some_and(Path::is_symlink) || path.is_symlink() {
            return Err(AppError::validation("Đường dẫn bản sao lưu không an toàn."));
        }
        if missing || !path.try_exists()? {
            let candidate = !missing && provisional.get(&id) == Some(&entry);
            if required.contains_key(&id) || (!candidate && previous.get(&id) != Some(&entry)) {
                return Err(unavailable());
            }
            continue;
        }
        if required.remove(&id).is_some_and(|saved| saved != entry) {
            return Err(unavailable());
        }
        let relative = &entry.relative;
        if path.canonicalize()? != source.join(relative) || !fs::symlink_metadata(path)?.is_file() {
            return Err(AppError::validation("Đường dẫn bản sao lưu không an toàn."));
        }
        moves.push(BackupMove {
            id,
            kind: entry.kind,
            relative: entry.relative,
            expected: entry.expected,
            digest: file_digest(path)?,
            original: entry.original,
        });
    }
    if !required.is_empty() {
        return Err(unavailable());
    }
    Ok(moves)
}

fn verify_moved_backup(
    staged: &Path,
    item: &BackupMove,
    check_space: impl FnOnce(&Path, u64) -> AppResult<()>,
) -> AppResult<PublishedEntry> {
    let invalid = || AppError::validation("Không xác minh được bản sao lưu khi chuyển kho.");
    let path = staged.join(&item.relative);
    let receipt = PublishedEntry::capture(staged, &path)?;
    if receipt.digest.as_ref() != Some(&item.digest) {
        return Err(invalid());
    }
    let mut archive = ZipArchive::new(fs::File::open(&path)?).map_err(|_| invalid())?;
    let mut hash = Sha256::new();
    if item.kind == "pre_update" {
        // Installer archives hash each entry name and contents in ZIP order.
        if archive.len() > MAX_PACKAGE_FILES {
            return Err(invalid());
        }
        let mut remaining = MAX_PACKAGE_BYTES;
        for index in 0..archive.len() {
            let entry = archive.by_index(index).map_err(|_| invalid())?;
            hash.update(entry.name().as_bytes());
            let n = std::io::copy(&mut entry.take(remaining + 1), &mut hash)?;
            remaining = remaining.checked_sub(n).ok_or_else(invalid)?;
        }
    } else {
        if archive.len() > MAX_BACKUP_FILES {
            return Err(invalid());
        }
        let entry = archive.by_name("manifest.json").map_err(|_| invalid())?;
        if std::io::copy(&mut entry.take(MAX_PACKAGE_BYTES + 1), &mut hash)? > MAX_PACKAGE_BYTES {
            return Err(invalid());
        }
    }
    if hex::encode(hash.finalize()) != item.expected {
        return Err(invalid());
    }
    if item.kind != "pre_update" {
        // All packages share one extraction directory per archive. Previous
        // archives have already been removed, so only the peak size is needed.
        let mut bytes = 0u64;
        for index in 0..archive.len() {
            let entry = archive.by_index_raw(index).map_err(|_| invalid())?;
            if entry.name().starts_with("packages/") && !entry.is_dir() {
                bytes = bytes
                    .checked_add(entry.size())
                    .filter(|n| *n <= MAX_BACKUP_BYTES)
                    .ok_or_else(invalid)?;
            }
        }
        check_space(staged, bytes)?;
        let temp = tempfile::tempdir_in(staged)?;
        inspect_backup_archive(archive, temp.path())?;
        temp.close()?;
    }
    if identity(&fs::symlink_metadata(&path)?) != receipt.identity {
        return Err(invalid());
    }
    Ok(receipt)
}

fn relink_backups(
    staged: &Path,
    destination: &Path,
    moves: &[BackupMove],
) -> AppResult<HashMap<PathBuf, PublishedEntry>> {
    let mut copy = rusqlite::Connection::open_with_flags(
        staged.join("skill_manager.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    copy.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA foreign_keys=ON;")?;
    let mut verified = HashMap::new();
    for item in moves {
        let receipt = verify_moved_backup(staged, item, check_disk_headroom)
            .map_err(|e| AppError::validation(format!("{} — {}", item.relative.display(), e.message)))?;
        verified.insert(item.relative.clone(), receipt);
    }
    let invalid = || AppError::validation("Không cập nhật được liên kết sao lưu.");
    let tx = copy.transaction()?;
    // Only the verified copy can forget the incident. Rollback keeps the source guard.
    tx.execute("DELETE FROM app_meta WHERE key IN (?1,?2)", [MISSING_BACKUPS, PRIOR_ABSENCES])?;
    for item in moves {
        let target = destination.join(&item.relative);
        let target = target.to_str().ok_or_else(invalid)?;
        if tx.execute(
            "UPDATE local_backups SET file_path=?1 WHERE backup_id=?2 AND file_path=?3
             AND manifest_hash=?4 AND kind=?5",
            params![target, item.id, item.original, item.expected, item.kind],
        )? != 1 {
            return Err(invalid());
        }
        tx.execute(
            "UPDATE app_meta SET value=json_set(value,'$.path',?1,'$.digest',?4,'$.stage_identity',NULL)
             WHERE key GLOB 'pre_download_backup_*' AND json_extract(value,'$.version') IN (1,2)
             AND json_extract(value,'$.backup_id')=?2 AND json_extract(value,'$.path')=?3
             AND (json_extract(value,'$.digest') IS NULL OR json_extract(value,'$.digest')=?4)",
            params![target,item.id,item.original,item.digest],
        )?;
        if item.kind == "conflicts" {
            tx.execute(
                "UPDATE app_meta SET value=?1 WHERE key GLOB 'conflict_archive_*' AND value=?2",
                params![target, item.original],
            )?;
        }
    }
    // An unregistered in-flight ZIP is not proof after a library move. Keep its files;
    // a resumed publication must prepare a fresh verified backup in the active library.
    tx.execute("DELETE FROM app_meta WHERE key GLOB 'pre_download_backup_*'
        AND json_extract(value,'$.phase')='prepared'
        AND NOT EXISTS(SELECT 1 FROM local_backups WHERE backup_id=json_extract(value,'$.backup_id'))",[])?;
    tx.execute(
        "INSERT INTO app_meta(key,value) VALUES ('storage_root',?1)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [destination.to_str().ok_or_else(invalid)?],
    )?;
    tx.commit()?;
    // Finalize all planned database writes before recording the rollback digest.
    copy.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_checkpoint(TRUNCATE);")?;
    Ok(verified)
}

// Only these entries may be removed on rollback. Never hand a published tree
// back to TempDir: other applications may already have written into it.
struct PublishedEntry {
    relative: PathBuf,
    identity: (u64, u64),
    size: u64,
    digest: Option<String>,
}

fn identity(meta: &fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

impl PublishedEntry {
    fn capture(root: &Path, path: &Path) -> AppResult<Self> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_dir() && !meta.is_file() {
            return Err(AppError::validation("Đối tượng không hợp lệ trong bản chép."));
        }
        Ok(Self {
            relative: path
                .strip_prefix(root)
                .map_err(|_| AppError::validation("Đường dẫn ngoài vùng tạm."))?
                .to_owned(),
            identity: identity(&meta),
            size: meta.len(),
            digest: if meta.is_file() {
                Some(file_digest(path)?)
            } else {
                None
            },
        })
    }

    fn matches(&self, path: &Path) -> bool {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return false;
        };
        if self.identity != identity(&meta) {
            return false;
        }
        match &self.digest {
            Some(digest) => {
                meta.is_file()
                    && self.size == meta.len()
                    && file_digest(path).is_ok_and(|hash| &hash == digest)
            }
            None => meta.is_dir(),
        }
    }

    fn reclaim(&self, root: &Path, private: &Path) -> AppResult<()> {
        let path = root.join(&self.relative);
        let changed = || AppError::validation("Bản chép đã thay đổi.");
        if !self.matches(&path) {
            return Err(changed());
        }
        if self.digest.is_none() {
            fs::remove_dir(path)?;
            return Ok(());
        }
        let isolated = private.join(uuid::Uuid::new_v4().to_string());
        crate::core::fs_atomic::atomic_publish_no_replace(&path, &isolated)?;
        if !self.matches(&isolated) || fs::remove_file(&isolated).is_err() {
            if crate::core::fs_atomic::atomic_publish_no_replace(&isolated, &path).is_err() {
                return Err(AppError::internal(format!(
                    "Tệp được giữ tại {}",
                    isolated.display()
                )));
            }
            return Err(changed());
        }
        Ok(())
    }
}

fn sqlite_sidecars_present(root: &Path) -> bool {
    ["-wal", "-shm", "-journal"].iter().any(|suffix| {
        let path = root.join(format!("skill_manager.db{suffix}"));
        !matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    })
}

fn rollback_publication(root: &Path, entries: &[PublishedEntry]) -> AppResult<()> {
    // Keep this directory on error if a file could not be restored to its old name.
    let private = tempfile::tempdir_in(root)?.keep();
    let dirs: HashMap<_, _> = entries
        .iter()
        .filter(|e| e.digest.is_none())
        .map(|e| (e.relative.as_path(), e))
        .collect();
    let mut incomplete = false;
    // If SQLite left a sidecar, keep its database together with it.
    let sidecars = sqlite_sidecars_present(root);
    for entry in entries.iter().rev() {
        if sidecars && entry.relative == Path::new("skill_manager.db") {
            incomplete = true;
            continue;
        }
        let safe = entry
            .relative
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
            .all(|p| dirs.get(p).is_some_and(|dir| dir.matches(&root.join(p))));
        if !safe || entry.reclaim(root, &private).is_err() {
            incomplete = true;
        }
    }
    if fs::remove_dir(&private).is_err() {
        return Err(AppError::internal(format!(
            "Kiểm tra tệp được giữ tại {}",
            private.display()
        )));
    }
    if incomplete {
        return Err(AppError::validation(
            "Đã giữ lại dữ liệu chưa thể xác minh hoặc dọn tại kho đích.",
        ));
    }
    Ok(())
}

fn publish_storage(
    staged: &Path,
    destination: &Path,
    mut verified: HashMap<PathBuf, PublishedEntry>,
    published: &mut Vec<PublishedEntry>,
) -> AppResult<()> {
    let mut trees = Vec::new();
    for name in ["packages", "backups", "staging", "skill_manager.db"] {
        let src = staged.join(name);
        let mut owned = Vec::new();
        for entry in WalkDir::new(&src).follow_root_links(false).follow_links(false) {
            let entry = entry?;
            let relative = entry
                .path()
                .strip_prefix(staged)
                .map_err(|_| AppError::validation("Đường dẫn ngoài vùng tạm."))?;
            let receipt = match verified.remove(relative) {
                Some(receipt) => receipt,
                None => PublishedEntry::capture(staged, entry.path())?,
            };
            owned.push(receipt);
        }
        trees.push((src, destination.join(name), owned));
    }
    if !verified.is_empty() {
        return Err(AppError::validation("Thiếu bản sao lưu đã kiểm tra."));
    }
    for (src, dest, owned) in trees {
        crate::core::fs_atomic::atomic_publish_no_replace(&src, &dest)?;
        published.extend(owned);
    }
    // SQLite must not open an unrelated journal or a replaced database.
    if sqlite_sidecars_present(destination) {
        return Err(AppError::validation("Không xác minh được tệp phụ SQLite ở đích."));
    }
    for entry in published {
        if !entry.matches(&destination.join(&entry.relative)) {
            return Err(AppError::validation(format!(
                "Bản chép đã thay đổi: {}",
                entry.relative.display()
            )));
        }
    }
    Ok(())
}

/// Migrates the library storage root safely with verification & rollback (AC33).
#[cfg(test)]
pub fn migrate_storage_root(db: &Database, raw_new_root: &str) -> AppResult<String> {
    migrate_storage_with(db, raw_new_root, || Ok(()), || Ok(()))
}

pub fn migrate_storage_with(
    db: &Database,
    raw_new_root: &str,
    prepare: impl FnOnce() -> AppResult<()>,
    activate: impl FnOnce() -> AppResult<()>,
) -> AppResult<String> {
    super::linked_sources::require_settled_journal(db)?;
    let requested = expand_user_path(raw_new_root)?;
    db.check_backup_path(&requested)?;
    let new_root = crate::core::fs_atomic::canonicalize_best_effort(&requested);
    super::folder_store::reject_active_overlap(&db.conn.lock().unwrap(),&new_root)?;
    let old_root = db.root_path().canonicalize()?;
    if new_root == old_root {
        return Ok(old_root.to_string_lossy().into_owned());
    }
    backups_missing(&old_root)?;
    let _source_gate = db.migration_gate(&old_root)?;
    if new_root.starts_with(&old_root) || old_root.starts_with(&new_root) {
        return Err(AppError::validation(
            "Thư mục mới không được lồng bên trong hoặc chứa thư mục thư viện hiện tại.",
        ));
    }

    // Compare directory components using the destination volume's rules.
    let sensitive=super::folder_native::case_sensitive(&new_root)?;
    let normalize=|p:&Path|->std::path::PathBuf {if sensitive {p.to_path_buf()}else{crate::core::validation::normalize_nfc(&p.to_string_lossy()).to_lowercase().into()}};
    let conn=db.conn.lock().unwrap();
    let roots={let mut q=conn.prepare("SELECT global_root FROM agents UNION SELECT canonical_path FROM scan_roots")?;let rows=q.query_map([],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;rows};
    drop(conn);
    let mut roots=roots;
    roots.extend(["~/.claude/skills","~/.codex/skills","~/.agents/skills","~/.config/opencode/skills","~/.gemini/skills","~/.hermes/skills"].map(String::from));
    for root in roots {
        if root.trim().is_empty(){continue;}
        let root=crate::core::fs_atomic::canonicalize_best_effort(&expand_user_path(&root)?);
        if normalize(&new_root).starts_with(normalize(&root)) {return Err(AppError::validation("Không thể đặt thư viện trong thư mục Skill của AI Agent."));}
    }

    let existed = new_root.try_exists()?;
    if !new_root.is_absolute()
        || requested.is_symlink()
        || (existed && fs::read_dir(&new_root)?.next().is_some())
    {
        return Err(AppError::validation(
            "Cần chọn thư mục trống, không phải liên kết.",
        ));
    }
    // Estimate size + verify disk headroom
    let mut required: u64 = 0;
    for entry in WalkDir::new(&old_root).follow_links(false) {
        if let Ok(e) = entry {
            if e.file_type().is_file() {
                required = required.saturating_add(e.metadata().map(|m| m.len()).unwrap_or(0));
            }
        }
    }
    check_disk_headroom(&new_root, required)?;

    fs::create_dir_all(&new_root)?;
    let destination_gate = crate::core::db::storage_gate(&new_root, true)?;
    let destination_id = identity(&destination_gate.metadata()?);
    let same_destination = |path: &Path| fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_dir() && identity(&m) == destination_id);
    if fs::read_dir(&new_root)?.next().is_some() {
        return Err(AppError::validation("Thư mục đích không còn trống."));
    }
    let staging = tempfile::tempdir_in(&new_root)?;
    let destination = new_root;
    let new_root = staging.path().to_path_buf();
    let missing = db.record_missing_backups()?;
    let backup_dir = old_root.join("backups");
    let dir_id = if missing {
        None
    } else {
        Some(identity(&fs::symlink_metadata(&backup_dir)?))
    };
    let provisional = if missing {
        HashMap::new()
    } else {
        db.observe_backup_absences()?
    };
    let moves = backup_moves(
        &db.conn.lock().unwrap(),
        &db.root_path(),
        &old_root,
        missing,
        &provisional,
    )?;
    db.recover_imports_before_move()?;
    {
        let conn = db.conn.lock().unwrap();
        if missing {
            fs::create_dir(new_root.join("backups"))?;
        }
        for sub in ["packages", "backups"] {
            let src_sub = old_root.join(sub);
            if sub == "backups" && missing {
                continue;
            }
            if !fs::symlink_metadata(&src_sub)?.is_dir() {
                return Err(AppError::validation("Thư mục nguồn không hợp lệ hoặc là liên kết."));
            }
            copy_dir_safe(
                &src_sub,
                &new_root.join(sub),
                MAX_BACKUP_BYTES,
                MAX_BACKUP_FILES,
                MAX_PACKAGE_DEPTH + 4,
            )?;
        }
        fs::create_dir_all(new_root.join("staging"))?;
        Database::check_imports_before_move(&conn)?;
        conn.execute(
            "VACUUM INTO ?1",
            params![new_root.join("skill_manager.db").to_string_lossy()],
        )?;
    }
    let verified = relink_backups(&new_root, &destination, &moves)?;
    {
        let check = rusqlite::Connection::open_with_flags(
            new_root.join("skill_manager.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        if check.prepare("PRAGMA foreign_key_check")?.exists([])?
            || check.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? != "ok"
        {
            return Err(AppError::validation("Không xác minh được dữ liệu đã chép."));
        }
        let mut stmt = check.prepare(
            "SELECT DISTINCT package_hash FROM skills WHERE package_hash IS NOT NULL AND state!='purged'",
        )?;
        for hash in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let hash = hash?;
            if crate::core::cas::inspect_package_dir(
                &crate::core::cas::CasStore::new(&new_root)?.package_dir(&hash),
                false,
            )?
            .package_hash
                != hash
            {
                return Err(AppError::validation("Gói đã chép sai mã băm."));
            }
        }
    }
    let new_root = destination;
    let mut published = Vec::new();
    let result = (|| -> AppResult<()> {
        if !same_destination(&new_root) {
            return Err(AppError::validation("Thư mục đích đã thay đổi."));
        }
        if backups_missing(&old_root)? != missing {
            return Err(AppError::validation("Thư mục sao lưu nguồn đã thay đổi."));
        }
        // All mandatory ZIPs passed verify_moved_backup. Recheck the source
        // before accepting a per-file absence, without changing source flags.
        if let Some(id) = dir_id {
            if identity(&fs::symlink_metadata(&backup_dir)?) != id {
                return Err(AppError::validation("Thư mục sao lưu nguồn đã thay đổi."));
            }
        }
        if !provisional.is_empty() {
            for item in provisional.values() {
                let path = old_root.join(&item.relative);
                db.check_backup_path(&path)?;
                if path.try_exists()? || staging.path().join(&item.relative).try_exists()? {
                    return Err(AppError::validation("Danh sách sao lưu đã thay đổi. Hãy thử lại."));
                }
            }
            for item in &moves {
                let path = Path::new(&item.original);
                db.check_backup_path(path)?;
                if file_digest(path)? != item.digest {
                    return Err(AppError::validation("Bản sao lưu nguồn đã thay đổi."));
                }
            }
        }
        publish_storage(staging.path(), &new_root, verified, &mut published)?;
        if !same_destination(&new_root) {
            return Err(AppError::validation("Thư mục đích đã thay đổi."));
        }
        db.switch_storage(&new_root, || {
            prepare()?;
            // Watcher setup can take time. Reuse the original verified receipts,
            // including the identities of the directories leading to each ZIP.
            if !same_destination(&new_root) {
                return Err(AppError::validation("Thư mục đích đã thay đổi."));
            }
            if !moves.is_empty() {
                let receipts: HashMap<_, _> = published
                    .iter()
                    .filter(|entry| entry.relative.starts_with("backups"))
                    .map(|entry| (entry.relative.as_path(), entry))
                    .collect();
                for item in &moves {
                    let mut prefix = PathBuf::new();
                    let valid = item.relative.iter().all(|part| {
                        prefix.push(part);
                        receipts.get(prefix.as_path()).is_some_and(|entry| {
                            entry.matches(&new_root.join(&prefix))
                        })
                    });
                    if !valid {
                        return Err(AppError::validation(format!(
                            "Bản sao lưu đã thay đổi: {}", item.relative.display()
                        )));
                    }
                }
            }
            activate()
        })
    })();
    if let Err(e) = result {
        if !same_destination(&new_root) {
            // Do not recursively clean through a replaced destination.
            let _ = staging.keep();
            return Err(AppError::internal(format!("{} Thư mục đích đã đổi. Đã giữ lại bản chép.", e.message)));
        }
        if e.code != "ROOT_UNCERTAIN" {
            if let Err(cleanup) = rollback_publication(&new_root, &published) {
                return Err(AppError::internal(format!(
                    "{} Đã giữ kho cũ. {}",
                    e.message, cleanup.message
                )));
            }
        }
        return Err(e);
    }
    let _ = db.append_log(
        "storage",
        "Đổi thư mục lưu trữ",
        &format!("Đã chuyển thư mục thư viện sang {}", new_root.display()),
    );
    Ok(new_root.to_string_lossy().into_owned())
}

#[cfg(test)]
mod archive_tests {
    use super::*;

    #[test]
    fn k1_partial_publication_and_k3_changed_archive() {
        for collision in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let source = tmp.path().join("stage");
            let dest = tmp.path().join("dest");
            fs::create_dir_all(&dest).unwrap();
            for dir in ["packages", "backups", "staging"] {
                fs::create_dir_all(source.join(dir)).unwrap();
            }
            fs::write(source.join("skill_manager.db"), "test").unwrap();
            fs::write(source.join("packages/owned"), "owned").unwrap();
            let archive = source.join("backups/check.zip");
            fs::write(&archive, "checked").unwrap();
            let receipt = PublishedEntry::capture(&source, &archive).unwrap();
            let verified = HashMap::from([(receipt.relative.clone(), receipt)]);
            if collision {
                fs::write(dest.join("backups"), "foreign").unwrap();
            } else {
                fs::write(&archive, "changed").unwrap();
            }
            let mut published = Vec::new();
            assert!(publish_storage(&source, &dest, verified, &mut published).is_err());
            assert!(dest.join("packages/owned").is_file());
            let cleanup = rollback_publication(&dest, &published);
            assert!(!dest.join("packages").exists());
            if collision {
                cleanup.unwrap();
                assert_eq!(fs::read(dest.join("backups")).unwrap(), b"foreign");
            } else {
                assert!(cleanup.is_err());
                assert_eq!(fs::read(dest.join("backups/check.zip")).unwrap(), b"changed");
            }
        }
    }

    #[test]
    fn k3_insufficient_space_and_incompatible_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let path = root.join("old.zip");
        let payload=br#"{"schema_version":"unsupported","created_at":"qa","groups":[],"skills":[],"catalog_repos":null,"package_hashes":[]}"#;
        let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
        zip.start_file("manifest.json", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(payload).unwrap();
        zip.finish().unwrap();
        let item = BackupMove {
            id: "qa".into(),
            kind: "pre-restore".into(),
            relative: "old.zip".into(),
            original: "old.zip".into(),
            expected: hex::encode(Sha256::digest(payload)),
            digest: file_digest(&path).unwrap(),
        };
        let insufficient = verify_moved_backup(root, &item, |dir, _| check_disk_headroom(dir, u64::MAX))
            .err()
            .unwrap();
        assert!(insufficient.message.contains("Không đủ dung lượng"));
        let err = verify_moved_backup(root, &item, check_disk_headroom)
            .err()
            .unwrap();
        assert!(err.message.contains("không được hỗ trợ"));
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }

    #[test]
    fn archive_publish_never_overwrites_and_copy_fallback_preserves_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let stage = temp.path().join(".archive.tmp");
        let dest = temp.path().join("archive.zip");
        fs::write(&stage, b"new archive").unwrap();
        fs::write(&dest, b"existing").unwrap();
        let db = Database::open(&temp.path().join("lib")).unwrap();
        assert!(publish_archive(&db, &stage, &dest, &fs::metadata(&stage).unwrap()).is_err());
        assert!(copy_archive_exclusive(&stage, &dest).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"existing");
        let copy = temp.path().join("copy.zip");
        for code in [libc::ENOSPC, libc::EACCES] {
            let failure = Err(std::io::Error::from_raw_os_error(code));
            assert!(finish_archive(&stage, &copy, failure).is_err());
            assert!(!copy.exists());
            assert!(stage.exists());
        }
        finish_archive(&stage, &copy, Err(std::io::Error::from_raw_os_error(libc::ENOTSUP))).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), b"new archive");
        assert!(!stage.exists());
        assert!(!unsupported_operation(&std::io::Error::from_raw_os_error(libc::ENOSPC)));
        assert!(!unsupported_operation(&std::io::Error::from_raw_os_error(libc::EACCES)));
        assert!(unsupported_operation(&std::io::Error::from_raw_os_error(libc::ENOTSUP)));
    }
}

#[cfg(test)]
mod recovery_regressions {
    use super::*;
    #[test]
    fn import_claim_cancel_and_interrupted_cleanup() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Database::open(tmp.path()).unwrap();
        let inspect =
            || import_inspect(&db, &[tmp.path().join("missing").to_string_lossy().into_owned()]).unwrap();
        let cancelled = inspect();
        import_cancel(&db, &cancelled.staging_id).unwrap();
        assert!(claim_import(&db, &cancelled.staging_id).is_err());
        let pending = inspect();
        let id = &pending.staging_id;
        let workspace = db.get_meta("workspace_uuid").unwrap().unwrap();
        db.set_meta("workspace_uuid", "other").unwrap();
        assert!(claim_import(&db, id).is_err());
        db.set_meta("workspace_uuid", &workspace).unwrap();
        let (root, _) = claim_import(&db, id).unwrap();
        assert!(import_cancel(&db, id).is_err());
        assert!(claim_import(&db, id).is_err());
        assert!(root.join("preview.json").exists());
        let dir = db.backups_dir().join("pre-import-replace");
        fs::create_dir_all(&dir).unwrap();
        let owned = dir.join(format!(".backup-{id}.tmp"));
        let published = dir.join("published.zip");
        let other = dir.join(".backup-other.tmp");
        for file in [&owned, &other, &published] {
            fs::write(file, "untouched").unwrap();
        }
        use std::os::unix::fs::MetadataExt;
        let meta=owned.metadata().unwrap();
        db.conn.lock().unwrap().execute(
            "UPDATE op_journal SET payload_json=json_set(payload_json,'$.backup_temp',?2,'$.temp_dev',?3,'$.temp_ino',?4) WHERE operation_uuid=?1",
            params![id,owned.to_string_lossy(),meta.dev(),meta.ino()],
        ).unwrap();
        let second = Database::open(tmp.path()).unwrap();
        assert!(root.is_dir() && owned.is_file());
        assert_eq!(second.recover_interrupted_journal().unwrap(), 0);
        drop(second);
        drop(db);
        let reopened = Database::open(tmp.path()).unwrap();
        assert!(!root.exists() && !owned.exists());
        assert!(published.exists() && other.exists());
        assert!(claim_import(&reopened, id).is_err());
    }

    #[test]
    fn partial_import_then_restore_damaged_store() {
        let tmp=tempfile::tempdir().unwrap();
        let db=Database::open(&tmp.path().join("db")).unwrap();
        let mut sources=Vec::new();
        for slug in ["first","second"] {
            let dir=tmp.path().join(slug);
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("SKILL.md"),format!("---\nname: {slug}\ndescription: valid\n---\nQA")).unwrap();
            sources.push(dir.to_string_lossy().to_string());
        }
        let preview=import_inspect(&db,&sources).unwrap();
        assert_eq!(preview.valid_count,2);
        fs::remove_dir_all(&preview.candidates[1].staging_dir).unwrap();
        let summary=import_commit(&db,&preview.staging_id,UNGROUPED_UUID,&preview.candidates,&[]).unwrap();
        assert_eq!((summary.ok_count,summary.error_count),(1,1));
        let (file,_)=create_local_backup(&db,&tmp.path().to_string_lossy(),"qa").unwrap();
        let hash=preview.candidates[0].package_hash.as_deref().unwrap();
        let pkg=db.cas().unwrap().package_dir(hash);
        fs::write(pkg.join("SKILL.md"),"broken").unwrap();
        assert!(restore_local_backup(&db,&file.to_string_lossy(),"unknown").is_err());
        assert_eq!(restore_local_backup(&db,&file.to_string_lossy(),"replace").unwrap().ok_count,1);
        assert_eq!(inspect_package_dir(&pkg,false).unwrap().package_hash,hash);
        assert!(fs::read_dir(db.backups_dir()).unwrap().any(|e|e.unwrap().file_name().to_string_lossy().starts_with("pre-restore-recovery-")));
    }
}
