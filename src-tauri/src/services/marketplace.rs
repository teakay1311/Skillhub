use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, ETAG, IF_NONE_MATCH, RETRY_AFTER, USER_AGENT};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::time::Duration;

use crate::core::cas::sanitize_relative_path;
use crate::core::db::Database;
use crate::core::error::{AppError, AppResult};
use crate::core::models::{
    CatalogEntryDto, CatalogRepoDto, SkillDto, SkillSource, MAX_PACKAGE_BYTES, MAX_PACKAGE_FILES,
    UNGROUPED_UUID,
};
use crate::core::validation::{
    normalize_key, parse_and_validate_skill_md, parse_github_url, scan_for_secrets,
};
use crate::services::library::{get_skill_by_uuid, store_package_metadata_tx};
use crate::services::transfer::create_local_backup;

#[derive(Debug, Clone)]
pub struct GitHubConfig {
    pub api_base: String,
    pub raw_base: String,
}

impl GitHubConfig {
    pub fn from_env() -> Self {
        let api_base = std::env::var("SKILL_MANAGER_GITHUB_API_BASE")
            .ok()
            .filter(|_| cfg!(test))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "https://api.github.com".into())
            .trim_end_matches('/')
            .to_string();
        let raw_base = std::env::var("SKILL_MANAGER_GITHUB_RAW_BASE")
            .ok()
            .filter(|_| cfg!(test))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "https://raw.githubusercontent.com".into())
            .trim_end_matches('/')
            .to_string();
        Self { api_base, raw_base }
    }
}

fn github_raw_url(base: &str, repo: &str, commit: &str, path: &str) -> AppResult<url::Url> {
    validate_repo(repo)?;
    let valid = commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit());
    let fixture = cfg!(test)
        && base.starts_with("http://127.0.0.1:")
        && !commit.is_empty()
        && commit
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !valid && !fixture {
        return Err(AppError::validation("Mã phiên bản GitHub không hợp lệ."));
    }
    let mut url =
        url::Url::parse(base).map_err(|_| AppError::validation("Địa chỉ GitHub không hợp lệ."))?;
    let clean = sanitize_relative_path(path)?;
    url.path_segments_mut()
        .map_err(|_| AppError::validation("Địa chỉ GitHub không hợp lệ."))?
        .pop_if_empty()
        .extend(repo.split('/'))
        .push(commit)
        .extend(clean.split('/'));
    Ok(url)
}

fn build_http_client() -> AppResult<reqwest::Client> {
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static("SkillManager/1.0"));
    headers.insert(
        "Accept",
        HeaderValue::from_static("application/vnd.github+json"),
    );
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .default_headers(headers)
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|e| AppError::internal(format!("Không thể tạo HTTP client GitHub: {}", e)))
}

fn map_github_error(status: reqwest::StatusCode, headers: &HeaderMap) -> AppError {
    let code = status.as_u16();
    if code == 403 || code == 429 {
        let retry_after = headers
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .or_else(|| {
                headers
                    .get("x-ratelimit-reset")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<i64>().ok())
                    .map(|reset| (reset - Utc::now().timestamp()).max(1) as u64)
            });
        let remaining = headers
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        if code == 429 || remaining == Some(0) || headers.contains_key(RETRY_AFTER) {
            return AppError::network(
                "RATE_LIMITED",
                "Đạt giới hạn truy cập GitHub API",
                "GitHub tạm thời giới hạn yêu cầu không đăng nhập. Vui lòng thử lại sau ít phút.",
                retry_after.or(Some(60)),
            );
        }
    }
    if code == 404 {
        return AppError::not_found(
            "Không tìm thấy repository hoặc thư mục Skill trên GitHub (chỉ hỗ trợ repository công khai).",
        );
    }
    AppError::network(
        "GITHUB_HTTP_ERROR",
        "Không thể kết nối GitHub",
        format!("GitHub API trả về mã lỗi HTTP {}.", code),
        None,
    )
}

#[derive(Debug, Deserialize)]
struct RepoInfoResp {
    default_branch: String,
    license: Option<RepoLicense>,
}

#[derive(Debug, Deserialize)]
struct RepoLicense {
    spdx_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct BranchInfoResp {
    name: String,
    commit: BranchCommit,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct BranchCommit {
    sha: String,
}

#[derive(Debug, Deserialize)]
struct GitTreeResp {
    sha: String,
    tree: Vec<GitTreeItem>,
    #[serde(default)]
    truncated: bool,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct GitTreeItem {
    path: String,
    #[serde(rename = "type")]
    item_type: String,
    #[serde(default)]
    size: u64,
}

fn evaluate_catalog_risk(skill_md: &str, files: &[String]) -> (String, Option<String>) {
    // Hard block dangerous / invalid packages
    if let Err(e) = parse_and_validate_skill_md(skill_md) {
        return ("blocked".into(), Some(e.message));
    }
    for f in files {
        if sanitize_relative_path(f).is_err() {
            return (
                "blocked".into(),
                Some("Gói chứa đường dẫn tệp không an toàn.".into()),
            );
        }
    }
    let secrets = scan_for_secrets("SKILL.md", skill_md.as_bytes());
    if !secrets.is_empty() {
        return (
            "blocked".into(),
            Some(format!("Phát hiện dấu hiệu khóa bí mật: {}", secrets[0])),
        );
    }
    // Flag review if package contains shell/python/js scripts or curl|sh patterns
    let lower = skill_md.to_lowercase();
    let has_scripts = files.iter().any(|f| {
        let fl = f.to_lowercase();
        fl.ends_with(".sh")
            || fl.ends_with(".bash")
            || fl.ends_with(".py")
            || fl.ends_with(".js")
            || fl.ends_with(".ts")
            || fl.starts_with("scripts/")
    });
    if has_scripts
        || lower.contains("curl ")
        || lower.contains("rm -rf")
        || lower.contains("sudo ")
    {
        return (
            "review".into(),
            Some("Gói có tệp kịch bản hoặc lệnh hệ thống — cần xem kỹ trước khi tải.".into()),
        );
    }
    ("none".into(), None)
}

/// Lists all curated and user-added GitHub Marketplace repositories (§8.1).
pub fn marketplace_list_repos(db: &Database) -> AppResult<Vec<CatalogRepoDto>> {
    let conn = db.conn.lock().unwrap();
    let mut stmt = conn.prepare(
        "SELECT repo_id, canonical_repo, enabled, index_state, entry_count, updated_at
         FROM catalog_repos
         WHERE deleted_at IS NULL
         ORDER BY canonical_repo ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(CatalogRepoDto {
                repo_id: r.get(0)?,
                repo: r.get(1)?,
                enabled: r.get::<_, i64>(2)? != 0,
                state: r.get(3)?,
                count: r.get::<_, i64>(4)? as usize,
                updated_at: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub(crate) fn validate_repo(repo: &str) -> AppResult<()> {
    if repo.split('/').count()!=2 || repo.split('/').any(|part| part.is_empty() || matches!(part,"."|"..") || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))) {
        return Err(AppError::validation("Tên owner/repo không hợp lệ."));
    }
    Ok(())
}

pub(crate) fn restore_repo(conn: &rusqlite::Connection, id: &str, repo: &str, enabled: bool, deleted: Option<&str>, keep_existing: bool) -> AppResult<()> {
    validate_repo(repo)?;
    let existing: Option<String> = conn.query_row("SELECT repo_id FROM catalog_repos WHERE canonical_repo=?1 COLLATE NOCASE",params![repo],|r|r.get(0)).optional()?;
    if let Some(key) = existing {
        if !keep_existing {
            conn.execute("UPDATE catalog_repos SET enabled=?1,deleted_at=?2 WHERE repo_id=?3",params![enabled,deleted,key])?;
        }
    } else {
        conn.execute("INSERT INTO catalog_repos(repo_id,canonical_repo,enabled,deleted_at) VALUES(?1,?2,?3,?4)",params![id,repo,enabled,deleted])?;
    }
    Ok(())
}

pub fn marketplace_add_repo(db: &Database, raw_input: &str) -> AppResult<CatalogRepoDto> {
    let trimmed = raw_input.trim();
    let canonical_repo = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let parsed = parse_github_url(trimmed, true)?;
        parsed.canonical_repo
    } else {
        let parts: Vec<&str> = trimmed.trim_matches('/').split('/').collect();
        if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
            return Err(AppError::validation(
                "Nhập repository theo dạng owner/repo hoặc URL GitHub HTTPS hợp lệ.",
            ));
        }
        format!("{}/{}", parts[0], parts[1])
    };

    validate_repo(&canonical_repo)?;
    let repo_id = uuid::Uuid::new_v4().to_string();
    let conn = db.conn.lock().unwrap();
    let existing: Option<String> = conn
        .query_row(
            "SELECT repo_id FROM catalog_repos WHERE LOWER(canonical_repo) = LOWER(?1) AND deleted_at IS NULL",
            params![canonical_repo],
            |r| r.get(0),
        )
        .optional()?;
    if existing.is_some() {
        return Err(AppError::validation(
            "Repository này đã có trong danh sách nguồn Marketplace.",
        ));
    }

    conn.execute(
        "INSERT INTO catalog_repos (repo_id, canonical_repo, enabled, index_state, entry_count, revision)
         VALUES (?1, ?2, 1, 'Chưa lập chỉ mục', 0, 1)
         ON CONFLICT(canonical_repo) DO UPDATE SET enabled = 1, deleted_at = NULL, etag=NULL,indexed_commit=NULL,entry_count=0,index_state='Chưa lập chỉ mục', revision = revision + 1",
        params![repo_id, canonical_repo],
    )?;
    let actual_id: String = conn.query_row(
        "SELECT repo_id FROM catalog_repos WHERE canonical_repo = ?1",
        params![canonical_repo],
        |r| r.get(0),
    )?;
    drop(conn);

    db.append_log("catalog_repo_add", "Đã thêm nguồn Marketplace", &canonical_repo)?;
    Ok(CatalogRepoDto {
        repo_id: actual_id,
        repo: canonical_repo,
        enabled: true,
        state: "Chưa lập chỉ mục".into(),
        count: 0,
        updated_at: None,
    })
}

pub fn marketplace_toggle_repo(db: &Database, repo_id: &str, enabled: bool) -> AppResult<()> {
    let conn = db.conn.lock().unwrap();
    let changed = conn.execute(
        "UPDATE catalog_repos SET enabled = ?1, revision = revision + 1 WHERE repo_id = ?2 AND deleted_at IS NULL",
        params![if enabled { 1 } else { 0 }, repo_id],
    )?;
    if changed == 0 {
        return Err(AppError::not_found("Không tìm thấy repository Marketplace."));
    }
    Ok(())
}

pub fn marketplace_remove_repo(db: &Database, repo_id: &str) -> AppResult<()> {
    let conn = db.conn.lock().unwrap();
    let now = Utc::now().to_rfc3339();
    conn.execute("DELETE FROM catalog_entries WHERE repo_id = ?1", params![repo_id])?;
    let changed = conn.execute(
        "UPDATE catalog_repos SET deleted_at = ?1, enabled = 0, etag=NULL,indexed_commit=NULL,entry_count=0,revision = revision + 1 WHERE repo_id = ?2",
        params![now, repo_id],
    )?;
    if changed == 0 {
        return Err(AppError::not_found("Không tìm thấy repository để xóa."));
    }
    Ok(())
}

/// Refreshes index for one repo or all enabled repos from GitHub REST API with ETag caching (§8.1, AC34, AC37).
pub async fn marketplace_refresh_index(
    db: &Database,
    repo_id_opt: Option<&str>,
    cfg: Option<GitHubConfig>,
) -> AppResult<Vec<CatalogRepoDto>> {
    let config = cfg.unwrap_or_else(GitHubConfig::from_env);
    let client = build_http_client()?;

    let targets: Vec<(String, String, Option<String>)> = {
        let conn = db.conn.lock().unwrap();
        let mut out = Vec::new();
        if let Some(rid) = repo_id_opt {
            let mut stmt = conn.prepare(
                "SELECT repo_id, canonical_repo, etag FROM catalog_repos WHERE repo_id = ?1 AND deleted_at IS NULL",
            )?;
            for r in stmt.query_map(params![rid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
                out.push(r?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT repo_id, canonical_repo, etag FROM catalog_repos WHERE enabled = 1 AND deleted_at IS NULL",
            )?;
            for r in stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
                out.push(r?);
            }
        }
        out
    };

    let mut first_error = None;
    for (repo_id, canonical_repo, prev_etag) in targets {
        let result: AppResult<()> = async {
        validate_repo(&canonical_repo)?;
        let repo_url = format!("{}/repos/{}", config.api_base, canonical_repo);
        let repo_resp = client.get(&repo_url).send().await.map_err(|e| {
            AppError::network(
                "GITHUB_OFFLINE",
                "Không thể kết nối GitHub",
                format!("Lỗi mạng khi đọc {}: {}", canonical_repo, e),
                None,
            )
        })?;
        if !repo_resp.status().is_success() {
            let err = map_github_error(repo_resp.status(), repo_resp.headers());
            return Err(err);
        }
        let info: RepoInfoResp = repo_resp.json().await.map_err(|e| {
            AppError::internal(format!("Phản hồi metadata repo không hợp lệ: {}", e))
        })?;
        let license = info
            .license
            .and_then(|l| l.spdx_id)
            .unwrap_or_else(|| "Unspecified".into());

        // Fetch recursive git tree with ETag conditional request
        let tree_url = format!(
            "{}/repos/{}/git/trees/{}?recursive=1",
            config.api_base, canonical_repo, info.default_branch
        );
        let mut req = client.get(&tree_url);
        let complete:bool=db.conn.lock().unwrap().query_row("SELECT entry_count>0 AND entry_count=(SELECT COUNT(*) FROM catalog_entries WHERE repo_id=?1) FROM catalog_repos WHERE repo_id=?1",params![repo_id],|r|r.get(0))?;
        if let Some(ref et) = prev_etag.filter(|_|complete) {
            req = req.header(IF_NONE_MATCH, et);
        }
        let tree_resp = req.send().await.map_err(|e| {
            AppError::network(
                "GITHUB_OFFLINE",
                "Không thể tải cây thư mục GitHub",
                format!("{}", e),
                None,
            )
        })?;

        if tree_resp.status().as_u16() == 304 {
            if !complete {return Err(AppError::validation("Bộ nhớ đệm chưa đầy đủ."));}
            // Unchanged — update timestamp only
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "UPDATE catalog_repos SET index_state = 'Đã cập nhật', updated_at = ?1 WHERE repo_id = ?2",
                params![Utc::now().to_rfc3339(), repo_id],
            )?;
            return Ok(());
        }
        if !tree_resp.status().is_success() {
            return Err(map_github_error(tree_resp.status(), tree_resp.headers()));
        }

        let new_etag = tree_resp
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let tree_body: GitTreeResp = tree_resp.json().await.map_err(|e| {
            AppError::internal(format!("Dữ liệu cây GitHub không hợp lệ: {}", e))
        })?;
        if tree_body.truncated { return Err(AppError::validation("Danh mục GitHub chưa đầy đủ. Đã giữ bộ nhớ đệm cũ.")); }
        let commit_sha = tree_body.sha.clone();

        // Find all skill directories containing SKILL.md
        let mut skill_dirs: Vec<String> = Vec::new();
        let mut files_by_dir: HashMap<String, Vec<String>> = HashMap::new();

        for item in &tree_body.tree {
            if item.item_type != "blob" {
                continue;
            }
            if item.path == "SKILL.md" {
                skill_dirs.push(String::new());
            } else if let Some(dir) = item.path.strip_suffix("/SKILL.md") {
                skill_dirs.push(dir.to_string());
            }
        }
        skill_dirs.sort();
        skill_dirs.dedup();

        for dir in &skill_dirs {
            let prefix = if dir.is_empty() {
                String::new()
            } else {
                format!("{}/", dir)
            };
            let mut dir_files = Vec::new();
            for item in &tree_body.tree {
                if item.item_type != "blob" {
                    continue;
                }
                if prefix.is_empty() {
                    dir_files.push(item.path.clone());
                } else if let Some(rel) = item.path.strip_prefix(&prefix) {
                    dir_files.push(rel.to_string());
                }
            }
            dir_files.sort();
            files_by_dir.insert(dir.clone(), dir_files);
        }

        let now = Utc::now().to_rfc3339();
        let mut indexed_entries = Vec::new();
        for dir in &skill_dirs {
            let raw_skill_path = if dir.is_empty() {
                "SKILL.md".to_string()
            } else {
                format!("{}/SKILL.md", dir)
            };
            let raw_url=github_raw_url(&config.raw_base,&canonical_repo,&commit_sha,&raw_skill_path)?;
            let md_text = match client.get(raw_url).send().await {
                Ok(r) if r.status().is_success() => r.text().await.map_err(|e| AppError::internal(e.to_string()))?,
                Ok(r)=>return Err(map_github_error(r.status(),r.headers())),
                Err(_) => return Err(AppError::validation("Không thể đọc đủ SKILL.md. Đã giữ danh mục cũ.")),
            };

            let files = files_by_dir.get(dir).cloned().unwrap_or_default();
            let (risk, _risk_note) = evaluate_catalog_risk(&md_text, &files);
            let parsed = parse_and_validate_skill_md(&md_text).ok();
            let slug_fallback = dir
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("root-skill")
                .to_string();
            let display_name = parsed
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or(slug_fallback);
            let description = parsed
                .as_ref()
                .map(|p| p.description.clone())
                .unwrap_or_else(|| "Không thể đọc mô tả SKILL.md".into());
            let category = category_for(
                parsed.as_ref().and_then(|p| p.metadata.get("category")).map(String::as_str),
                &format!("{dir} {display_name} {description}"),
                None,
            );
            let requirements = parsed
                .as_ref()
                .and_then(|p| p.compatibility.clone())
                .unwrap_or_default();

            indexed_entries.push((
                dir.clone(),
                display_name,
                description,
                category,
                requirements,
                risk,
                files,
                md_text,
            ));
        }

        {
            let mut conn = db.conn.lock().unwrap();
            let tx = conn.transaction()?;
            tx.execute("DELETE FROM catalog_entries WHERE repo_id = ?1", params![repo_id])?;
            for (dir, name, desc, cat, reqs, risk, files, md) in &indexed_entries {
                let entry_id = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO catalog_entries (
                        entry_id, repo_id, canonical_repo, skill_dir, display_name, description,
                        category, commit_sha, updated_at, license, requirements, risk, files_json, skill_md_cache
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                    params![
                        entry_id,
                        repo_id,
                        canonical_repo,
                        dir,
                        name,
                        desc,
                        cat,
                        commit_sha,
                        now,
                        license,
                        reqs,
                        risk,
                        serde_json::to_string(files)?,
                        md
                    ],
                )?;
            }
            let state_label = if tree_body.truncated {
                "Đã lập chỉ mục (cắt bớt cây lớn)"
            } else {
                "Đã cập nhật"
            };
            tx.execute(
                "UPDATE catalog_repos
                 SET etag = ?1, indexed_commit = ?2, entry_count = ?3, index_state = ?4, updated_at = ?5
                 WHERE repo_id = ?6",
                params![
                    new_etag,
                    commit_sha,
                    indexed_entries.len() as i64,
                    state_label,
                    now,
                    repo_id
                ],
            )?;
            tx.commit()?;
        }
        Ok(())
        }.await;
        if let Err(e) = result {
            db.conn.lock().unwrap().execute("UPDATE catalog_repos SET index_state=?1 WHERE repo_id=?2",params![format!("Lỗi: {}", e.title), repo_id])?;
            first_error.get_or_insert(e);
        }
    }
    if let Some(e) = first_error { return Err(e); }
    marketplace_list_repos(db)
}

// §16.5. The order breaks ties. A cached label is only a fallback when metadata is unavailable.
const CATEGORY_RULES_V1: &[(&str, &[&str])] = &[
    ("Coding", &["code", "coding", "dev/", "git", "programming"]),
    ("Nội dung", &["content", "writing", "nội dung"]),
    ("Prompt AI", &["prompt"]),
    ("Thiết kế", &["design", "figma", "thiết kế"]),
    ("Nghiên cứu", &["research", "nghiên cứu"]),
    ("Văn phòng", &["office", "excel", "pdf", "văn phòng"]),
    ("Khác", &[]),
];

fn category_for(declared: Option<&str>, text: &str, cached: Option<&str>) -> String {
    if let Some(label) = declared.or(cached) {
        let normalized = normalize_key(label);
        if let Some((name, _)) = CATEGORY_RULES_V1.iter().find(|(name, _)| normalize_key(name) == normalized) {
            return name.to_string();
        }
    }
    let text = normalize_key(text);
    CATEGORY_RULES_V1.iter()
        .find(|(_, words)| words.iter().any(|word| text.contains(word)))
        .map_or("Khác", |(name, _)| *name)
        .to_string()
}

type LocalSkills = Vec<(String,String,String,Option<String>)>;
type StatusIndex = (LocalSkills,std::collections::HashSet<String>);
fn status_index(db: &Database) -> AppResult<StatusIndex> {
    let conn = db.conn.lock().unwrap();
    let mut stmt = conn.prepare("SELECT skill_uuid,state,COALESCE(package_hash,''),source_json FROM skills WHERE state IN ('active','trash')")?;
    let skills = stmt.query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?.collect::<Result<_,_>>()?;
    let mut stmt = conn.prepare("SELECT DISTINCT observed_hash FROM physical_installations WHERE presence='present' AND observed_hash IS NOT NULL")?;
    let observed = stmt.query_map([],|r|r.get(0))?.collect::<Result<_,_>>()?;
    Ok((skills, observed))
}

fn compute_entry_status(
    index: &StatusIndex,
    canonical_repo: &str,
    skill_dir: &str,
    commit_sha: &str,
    risk: &str,
    package_hash_opt: Option<&str>,
) -> AppResult<(String, Option<String>, Option<String>)> {
    let source_key = format!("{}:{}", canonical_repo.to_lowercase(), skill_dir.trim_matches('/'));
    let skills = &index.0;
    // 2. Check active skills by source.key (Đã tải vs Có cập nhật)
    for (suuid, st, phash, sjson) in skills {
        if st != "active" {
            continue;
        }
        if let Some(src) = sjson.as_deref().and_then(|j| serde_json::from_str::<SkillSource>(j).ok()) {
            if src.key.to_lowercase() == source_key {
                if risk=="blocked" || src.commit_sha == commit_sha || package_hash_opt == Some(src.upstream_base_hash.as_str()) {
                    let locally_edited = !src.upstream_base_hash.is_empty() && phash != &src.upstream_base_hash;
                    let note = if locally_edited {
                        Some("Đã chỉnh sửa cục bộ so với bản tải về.".into())
                    } else {
                        None
                    };
                    return Ok(("Đã tải".into(), note, Some(suuid.clone())));
                } else {
                    let locally_edited = !src.upstream_base_hash.is_empty() && phash != &src.upstream_base_hash;
                    let note = if locally_edited {
                        Some("Có bản mới trên GitHub và bạn cũng có chỉnh sửa cục bộ.".into())
                    } else {
                        Some("Có bản cập nhật mới từ nguồn GitHub.".into())
                    };
                    return Ok(("Có cập nhật".into(), note, Some(suuid.clone())));
                }
            }
        }
    }

    // 1. Check trash match first
    for (suuid, st, phash, sjson) in skills {
        if st != "trash" {
            continue;
        }
        let matched_source = sjson
            .as_deref()
            .and_then(|j| serde_json::from_str::<SkillSource>(j).ok())
            .map(|s| s.key.to_lowercase() == source_key)
            .unwrap_or(false);
        let matched_hash = package_hash_opt.map(|h| !h.is_empty() && h == phash).unwrap_or(false);
        if matched_source || matched_hash {
            return Ok((
                "Trong thùng rác".into(),
                Some("Skill này đang nằm trong Thùng rác cục bộ.".into()),
                Some(suuid.clone()),
            ));
        }
    }

    if risk == "blocked" {
        return Ok((
            "Bị chặn".into(),
            Some("Gói không hợp lệ hoặc chứa nội dung nhạy cảm bị chặn.".into()),
            None,
        ));
    }

    // 3. Check active skills by package_hash OR scanner observation ("Có trên máy")
    if let Some(cat_hash) = package_hash_opt {
        if !cat_hash.is_empty() {
            for (suuid, st, phash, _) in skills {
                if st == "active" && phash == cat_hash {
                    return Ok((
                        "Có trên máy".into(),
                        Some("Nội dung trùng khớp với một skill cục bộ khác.".into()),
                        Some(suuid.clone()),
                    ));
                }
            }
            if index.1.contains(cat_hash) {
                return Ok((
                    "Có trên máy".into(),
                    Some("Phát hiện bản cài đặt giống hệt trên AI Agent.".into()),
                    None,
                ));
            }
        }
    }

    Ok(("Chưa tải".into(), None, None))
}

/// Lists all indexed catalog entries with dynamically computed §16.5 status (GAP-06, GAP-17).
pub fn marketplace_list_entries(
    db: &Database,
    query: &str,
    category: Option<&str>,
    repo_filter: Option<&str>,
) -> AppResult<Vec<CatalogEntryDto>> {
    let raw_rows: Vec<(
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
    )> = {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT ce.entry_id, ce.canonical_repo, ce.skill_dir, ce.display_name, ce.description,
                    ce.category, ce.commit_sha, ce.updated_at, ce.license, ce.requirements, ce.risk,
                    ce.files_json, ce.skill_md_cache, ce.package_hash
             FROM catalog_entries ce
             JOIN catalog_repos cr ON cr.repo_id = ce.repo_id
             WHERE cr.enabled = 1 AND cr.deleted_at IS NULL
             ORDER BY ce.display_name ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                    r.get(12)?,
                    r.get(13)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };

    let q_norm = normalize_key(query);
    let index = status_index(db)?;
    let mut out = Vec::new();
    for (
        entry_id,
        canonical_repo,
        skill_dir,
        name,
        description,
        cat,
        commit_sha,
        updated_at,
        license,
        requirements,
        risk,
        files_json,
        skill_md_cache,
        pkg_hash,
    ) in raw_rows
    {
        if let Some(rf) = repo_filter {
            if !rf.is_empty() && rf != "ALL" && !canonical_repo.eq_ignore_ascii_case(rf) {
                continue;
            }
        }
        let parsed = skill_md_cache.as_deref().and_then(|md| parse_and_validate_skill_md(md).ok());
        let cat = category_for(
            parsed.as_ref().and_then(|p| p.metadata.get("category")).map(String::as_str),
            &format!("{skill_dir} {name} {description}"),
            parsed.is_none().then_some(cat.as_str()),
        );
        if let Some(cf) = category {
            if !cf.is_empty() && cf != "Tất cả" && !cat.eq_ignore_ascii_case(cf) {
                continue;
            }
        }
        if !q_norm.is_empty() {
            let hay = normalize_key(&format!("{} {} {} {}", name, description, canonical_repo, skill_dir));
            if !hay.contains(&q_norm) {
                continue;
            }
        }

        let (status, status_note, local_skill_uuid) = compute_entry_status(
            &index,
            &canonical_repo,
            &skill_dir,
            &commit_sha,
            &risk,
            pkg_hash.as_deref(),
        )?;
        let files: Vec<String> = serde_json::from_str(&files_json).unwrap_or_default();
        let rev = commit_sha.chars().take(7).collect::<String>();
        let key = format!("{}:{}", canonical_repo.to_lowercase(), skill_dir.trim_matches('/'));

        out.push(CatalogEntryDto {
            package_hash: pkg_hash,
            entry_id,
            key,
            name,
            description,
            repo: canonical_repo,
            category: cat,
            path: skill_dir,
            commit_sha,
            rev,
            date: updated_at,
            license,
            requirements,
            risk,
            files,
            skill_md: skill_md_cache.unwrap_or_default(),
            status,
            status_note,
            local_skill_uuid,
        });
    }

    Ok(out)
}

/// Resolves a direct GitHub HTTPS URL (repo, `tree/<ref>/<dir>`, or `blob/<ref>/<dir>/SKILL.md`),
/// properly handling branches containing `/` via longest-prefix branch matching (AC35).
pub async fn marketplace_inspect_url(
    db: &Database,
    raw_url: &str,
    cfg: Option<GitHubConfig>,
) -> AppResult<CatalogEntryDto> {
    let parsed = parse_github_url(raw_url, false)?;
    let config = cfg.unwrap_or_else(GitHubConfig::from_env);
    let client = build_http_client()?;
    let canonical_repo = parsed.canonical_repo.clone();

    // Fetch repo default branch & license
    let repo_resp = client
        .get(format!("{}/repos/{}", config.api_base, canonical_repo))
        .send()
        .await
        .map_err(|e| AppError::network("GITHUB_OFFLINE", "Không thể kết nối GitHub", format!("{}", e), None))?;
    if !repo_resp.status().is_success() {
        return Err(map_github_error(repo_resp.status(), repo_resp.headers()));
    }
    let repo_info: RepoInfoResp = repo_resp.json().await.map_err(|e| AppError::internal(format!("{}", e)))?;
    let license = repo_info
        .license
        .and_then(|l| l.spdx_id)
        .unwrap_or_else(|| "Unspecified".into());

    // Resolve (ref, skill_dir) even when branch name contains '/' (e.g. feature/v2/skills/demo)
    let tail_joined = if parsed.tail_segments.is_empty() {
        None
    } else {
        Some(parsed.tail_segments.join("/"))
    };
    let (resolved_ref, skill_dir) = if let Some(ref tail) = tail_joined {
        let branches_resp = client
            .get(format!("{}/repos/{}/branches?per_page=100", config.api_base, canonical_repo))
            .send()
            .await
            .ok();
        let mut branch_names: Vec<String> = Vec::new();
        if let Some(br) = branches_resp {
            if br.status().is_success() {
                if let Ok(list) = br.json::<Vec<BranchInfoResp>>().await {
                    branch_names = list.into_iter().map(|b| b.name).collect();
                }
            }
        }
        // Longest-prefix match against branch names
        branch_names.sort_by(|a, b| b.len().cmp(&a.len()));
        let mut matched: Option<(String, String)> = None;
        for bname in &branch_names {
            if tail == bname {
                matched = Some((bname.clone(), String::new()));
                break;
            }
            if let Some(rest) = tail.strip_prefix(&format!("{}/", bname)) {
                let dir = rest
                    .strip_suffix("/SKILL.md")
                    .or_else(|| rest.strip_suffix("SKILL.md"))
                    .unwrap_or(rest)
                    .trim_matches('/')
                    .to_string();
                matched = Some((bname.clone(), dir));
                break;
            }
        }
        matched.unwrap_or_else(|| {
            let mut parts = tail.splitn(2, '/');
            let r = parts.next().unwrap_or(&repo_info.default_branch).to_string();
            let rest = parts.next().unwrap_or("");
            let dir = rest
                .strip_suffix("/SKILL.md")
                .or_else(|| rest.strip_suffix("SKILL.md"))
                .unwrap_or(rest)
                .trim_matches('/')
                .to_string();
            (r, dir)
        })
    } else {
        (repo_info.default_branch.clone(), String::new())
    };

    // Fetch recursive tree for resolved_ref
    let tree_resp = client
        .get(format!(
            "{}/repos/{}/git/trees/{}?recursive=1",
            config.api_base, canonical_repo, resolved_ref
        ))
        .send()
        .await
        .map_err(|e| AppError::network("GITHUB_OFFLINE", "Không thể đọc cây tệp GitHub", format!("{}", e), None))?;
    if !tree_resp.status().is_success() {
        return Err(map_github_error(tree_resp.status(), tree_resp.headers()));
    }
    let tree_body: GitTreeResp = tree_resp
        .json()
        .await
        .map_err(|e| AppError::internal(format!("{}", e)))?;
    if tree_body.truncated {
        return Err(AppError::validation("Danh mục GitHub chưa đầy đủ."));
    }
    let commit_sha = tree_body.sha.clone();

    let prefix = if skill_dir.is_empty() {
        String::new()
    } else {
        format!("{}/", skill_dir)
    };
    let mut files: Vec<String> = tree_body
        .tree
        .iter()
        .filter(|i| i.item_type == "blob")
        .filter_map(|i| {
            if prefix.is_empty() {
                Some(i.path.clone())
            } else {
                i.path.strip_prefix(&prefix).map(|s| s.to_string())
            }
        })
        .collect();
    files.sort();
    if !files.iter().any(|f| f == "SKILL.md") {
        return Err(AppError::validation(
            "Thư mục GitHub được chọn không chứa tệp SKILL.md hợp lệ.",
        ));
    }

    let raw_md_path = if skill_dir.is_empty() {
        "SKILL.md".to_string()
    } else {
        format!("{}/SKILL.md", skill_dir)
    };
    let md_resp = client
        .get(github_raw_url(
            &config.raw_base,
            &canonical_repo,
            &commit_sha,
            &raw_md_path,
        )?)
        .send()
        .await
        .map_err(|e| AppError::network("GITHUB_OFFLINE", "Không thể tải SKILL.md", format!("{}", e), None))?;
    if !md_resp.status().is_success() {
        return Err(map_github_error(md_resp.status(), md_resp.headers()));
    }
    let skill_md = md_resp.text().await.map_err(|e| AppError::internal(format!("{}", e)))?;
    let (risk, _) = evaluate_catalog_risk(&skill_md, &files);
    let parsed_md = parse_and_validate_skill_md(&skill_md).ok();
    let name = parsed_md
        .as_ref()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| skill_dir.rsplit('/').next().unwrap_or("skill").to_string());
    let description = parsed_md
        .as_ref()
        .map(|p| p.description.clone())
        .unwrap_or_default();
    let requirements = parsed_md
        .as_ref()
        .and_then(|p| p.compatibility.clone())
        .unwrap_or_default();
    let (status, status_note, local_skill_uuid) =
        compute_entry_status(&status_index(db)?, &canonical_repo, &skill_dir, &commit_sha, &risk, None)?;

    let key = format!("{}:{}", canonical_repo.to_lowercase(), skill_dir.trim_matches('/'));
    Ok(CatalogEntryDto {
        package_hash: None,
        entry_id: format!("url:{}", key),
        key,
        name,
        description,
        repo: canonical_repo,
        category: "URL trực tiếp".into(),
        path: skill_dir,
        commit_sha: commit_sha.clone(),
        rev: commit_sha.chars().take(7).collect(),
        date: Utc::now().to_rfc3339(),
        license,
        requirements,
        risk,
        files,
        skill_md,
        status,
        status_note,
        local_skill_uuid,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketplaceDownloadRequest {
    pub repo: String,
    pub path: String,
    pub commit_sha: String,
    pub files: Vec<String>,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub requirements: String,
    #[serde(default)]
    pub group_uuid: Option<String>,
    #[serde(default)]
    pub accept_review_risk: bool,
    #[serde(default)]
    pub conflict_action: Option<String>, // replace | keep_separate
    #[serde(default)]
    pub git_ref: Option<String>,
    #[serde(default)]
    pub target_skill_uuid: Option<String>,
}

/// Downloads a skill package from GitHub into staging, validates & checks risk gates, and stores into Library CAS (§8.2, AC36, AC38).
/// NEVER auto-installs onto any AI Agent (Invariant #5).
pub async fn marketplace_download(
    db: &Database,
    req: MarketplaceDownloadRequest,
    cfg: Option<GitHubConfig>,
) -> AppResult<SkillDto> {
    download_checked(db, req, cfg, None).await
}

async fn download_checked(
    db: &Database,
    req: MarketplaceDownloadRequest,
    cfg: Option<GitHubConfig>,
    expected_hash: Option<&str>,
) -> AppResult<SkillDto> {
    validate_repo(&req.repo)?;
    if !req.path.is_empty() && sanitize_relative_path(&req.path)? != req.path {
        return Err(AppError::validation("Đường dẫn nguồn không hợp lệ."));
    }
    let mut seen = std::collections::HashSet::new();
    for path in &req.files {
        let clean = sanitize_relative_path(path)?;
        if &clean != path
            || clean.split('/').count() > crate::core::models::MAX_PACKAGE_DEPTH
            || !seen.insert(crate::core::validation::normalize_key(&clean))
        {
            return Err(AppError::validation("Đường dẫn tệp trùng hoặc quá sâu."));
        }
    }
    if req.files.is_empty() || !req.files.iter().any(|f| f == "SKILL.md") {
        return Err(AppError::validation("Gói Skill trên GitHub thiếu tệp SKILL.md."));
    }
    if req.files.len() > MAX_PACKAGE_FILES {
        return Err(AppError::validation(format!(
            "Gói Skill vượt quá giới hạn tối đa {} tệp.",
            MAX_PACKAGE_FILES
        )));
    }

    let config = cfg.unwrap_or_else(GitHubConfig::from_env);
    let client = build_http_client()?;

    let stage = tempfile::tempdir_in(db.root_path().join("staging"))?;
    let stage_dir = stage.path().to_path_buf();

    let mut total_bytes: u64 = 0;
    for rel in &req.files {
        let safe_rel = sanitize_relative_path(rel)?;
        let remote_path = if req.path.trim_matches('/').is_empty() {
            rel.clone()
        } else {
            format!("{}/{}", req.path.trim_matches('/'), rel)
        };
        let url = github_raw_url(&config.raw_base, &req.repo, &req.commit_sha, &remote_path)?;
        let resp = client.get(url).send().await.map_err(|e| {
            let _ = fs::remove_dir_all(&stage_dir);
            AppError::network("GITHUB_OFFLINE", "Tải tệp từ GitHub thất bại", format!("{}", e), None)
        })?;
        if !resp.status().is_success() {
            let err = map_github_error(resp.status(), resp.headers());
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(err);
        }
        let bytes = resp.bytes().await.map_err(|e| {
            let _ = fs::remove_dir_all(&stage_dir);
            AppError::internal(format!("Lỗi đọc luồng tải tệp: {}", e))
        })?;
        total_bytes = total_bytes.saturating_add(bytes.len() as u64);
        if total_bytes > MAX_PACKAGE_BYTES {
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(AppError::validation(
                "Dung lượng gói Skill vượt quá giới hạn 100 MiB.",
            ));
        }
        let dest = stage_dir.join(&safe_rel);
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p)?;
        }
        std::io::Write::write_all(&mut fs::File::create_new(&dest)?, &bytes)?;
    }

    let skill_md_text = fs::read_to_string(stage_dir.join("SKILL.md")).unwrap_or_default();
    let (risk, risk_reason) = evaluate_catalog_risk(&skill_md_text, &req.files);
    if risk == "blocked" {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(AppError::security_blocked(
            "Gói bị chặn tải xuống",
            risk_reason.unwrap_or_else(|| "Gói không đạt kiểm tra an toàn.".into()),
        ));
    }
    if (risk == "review" || matches!(req.license.trim(), "" | "Unspecified" | "Chưa đối chiếu" | "NOASSERTION")) && !req.accept_review_risk {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(AppError::conflict(
            "REVIEW_REQUIRED", "Cần xem xét nguồn",
            "Hãy xem xét giấy phép hoặc tệp kịch bản trước khi tiếp tục.", None,
        ));
    }

    let cas = db.cas()?;
    let checked = crate::core::cas::inspect_package_dir(&stage_dir,false)?;
    if !checked.safety_reasons.is_empty() {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(AppError::security_blocked("Gói bị chặn","Gói chứa tệp nhạy cảm."));
    }
    if req.target_skill_uuid.is_some() && checked.validation_error.is_none() {
        let backup_dir = db.root_path().join("backups").join("pre-upstream-update");
        create_local_backup(db, &backup_dir.to_string_lossy(), "pre_upstream_update")?;
    }
    let stored = cas.store_package(&stage_dir, false)?;
    let _ = fs::remove_dir_all(&stage_dir);

    let parsed = stored.parsed.as_ref().ok_or_else(|| {
        AppError::validation(
            stored
                .validation_error
                .clone()
                .unwrap_or_else(|| "SKILL.md không hợp lệ.".into()),
        )
    })?;

    let source_key = format!("{}:{}", req.repo.to_lowercase(), req.path.trim_matches('/'));
    let source = SkillSource {
        provider: "GitHub".into(),
        repo: req.repo.clone(),
        path: req.path.clone(),
        r#ref: req.git_ref.clone().unwrap_or_default(),
        commit_sha: req.commit_sha.clone(),
        rev: req.commit_sha.chars().take(7).collect(),
        package_hash: stored.package_hash.clone(),
        upstream_base_hash: stored.package_hash.clone(),
        license: req.license.clone(),
        requirements: req.requirements.clone(),
        key: source_key.clone(),
    };
    let source_json = serde_json::to_string(&source)?;
    let now = Utc::now().to_rfc3339();
    let target_group = req.group_uuid.unwrap_or_else(|| UNGROUPED_UUID.to_string());

    let skill_uuid = {
        let mut conn = db.conn.lock().unwrap();
        let tx = conn.transaction()?;
        store_package_metadata_tx(&tx, &stored)?;

        let existing_target: Option<String> = if let Some(ref explicit_uuid) = req.target_skill_uuid {
            tx.query_row(
                "SELECT skill_uuid FROM skills WHERE skill_uuid = ?1 AND state = 'active'",
                params![explicit_uuid],
                |r| r.get(0),
            )
            .optional()?
        } else {
            tx.query_row(
                "SELECT skill_uuid FROM skills WHERE state = 'active' AND LOWER(slug) = LOWER(?1) LIMIT 1",
                params![parsed.name],
                |r| r.get(0),
            )
            .optional()?
        };

        if let Some(hash) = expected_hash {
            let unchanged = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM skills WHERE skill_uuid=?1 AND state='active' AND package_hash=?2)",
                params![existing_target, hash], |r| r.get::<_, bool>(0),
            )?;
            if !unchanged {
                return Err(AppError::validation("Skill đã thay đổi. Vui lòng mở lại bản cập nhật."));
            }
        }
        let chosen_uuid = match (existing_target, req.conflict_action.as_deref()) {
            (Some(exist_id), Some("replace")) => {
                tx.execute(
                    "UPDATE skills SET package_hash = ?1, source_json = ?2, revision = revision + 1, updated_at = ?3 WHERE skill_uuid = ?4",
                    params![stored.package_hash, source_json, now, exist_id],
                )?;
                tx.execute("UPDATE physical_installations SET integrity=CASE WHEN observed_hash=?1 THEN 'same' ELSE 'old' END WHERE owner_skill_uuid=?2 AND presence='present' AND integrity IN ('same','old')", params![stored.package_hash,exist_id])?;
                let (name, desc): (String,String) = tx.query_row("SELECT display_name,COALESCE(description_override,?2) FROM skills WHERE skill_uuid=?1",params![exist_id,parsed.description],|r|Ok((r.get(0)?,r.get(1)?)))?;
                Database::upsert_skill_fts(&tx,&exist_id,&name,&desc,&stored.skill_md_text,true)?;
                exist_id
            }
            (Some(_), None) => {
                return Err(AppError::conflict(
                    "DOWNLOAD_SLUG_CONFLICT",
                    "Trùng tên Skill trong Thư viện",
                    format!(
                        "Skill '{}' đã tồn tại trong Thư viện. Chọn Thay thế hoặc Giữ cả hai.",
                        parsed.name
                    ),
                    None,
                ));
            }
            (existing_opt, _) => {
                let dname = if existing_opt.is_some() {
                    format!("{} (GitHub)", parsed.name)
                } else {
                    parsed.name.clone()
                };
                let new_id = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO skills (skill_uuid, display_name, group_uuid, slug, package_hash, source_json, revision, state, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 'active', ?7, ?7)",
                    params![
                        new_id,
                        dname,
                        target_group,
                        parsed.name,
                        stored.package_hash,
                        source_json,
                        now
                    ],
                )?;
                tx.execute(
                    "INSERT INTO skills_fts (skill_uuid, display_name, description, skill_md) VALUES (?1, ?2, ?3, ?4)",
                    params![new_id, dname, parsed.description, stored.skill_md_text],
                )?;
                new_id
            }
        };

        // Also cache package_hash back into catalog_entries if matching entry exists
        let _ = tx.execute(
            "UPDATE catalog_entries SET package_hash = ?1 WHERE LOWER(canonical_repo) = LOWER(?2) AND skill_dir = ?3 AND commit_sha=?4",
            params![stored.package_hash, req.repo, req.path,req.commit_sha],
        );
        tx.commit()?;
        chosen_uuid
    };

    db.append_log(
        "marketplace_download",
        "Đã tải Skill từ Marketplace",
        &format!("{} ({}) -> chỉ lưu vào Thư viện, chưa tự cài lên AI Agent", parsed.name, req.repo),
    )?;

    get_skill_by_uuid(db, &skill_uuid)
}

/// Updates an existing Library skill from its GitHub upstream after creating a full-package local backup (AC39).
/// Leaves installed Agent copies untouched (user explicitly updates Agents via `update-conflict`).
pub async fn marketplace_update_skill(
    db: &Database,
    skill_uuid: &str,
    accept_review_risk: bool,
    expected_commit: &str,
    expected_hash: &str,
    cfg: Option<GitHubConfig>,
) -> AppResult<SkillDto> {
    let existing = get_skill_by_uuid(db, skill_uuid)?;
    let source = existing.source.clone().ok_or_else(|| {
        AppError::validation("Skill này không có nguồn GitHub để kiểm tra cập nhật.")
    })?;

    validate_repo(&source.repo)?;
    if existing.package_hash != expected_hash {
        return Err(AppError::validation("Skill đã thay đổi. Vui lòng mở lại bản cập nhật."));
    }
    let config = cfg.clone().unwrap_or_else(GitHubConfig::from_env);
    let resolved_branch = if !source.r#ref.trim().is_empty() {
        source.r#ref.trim().to_string()
    } else {
        let client = build_http_client()?;
        let repo_resp = client
            .get(format!("{}/repos/{}", config.api_base, source.repo))
            .send()
            .await
            .map_err(|e| AppError::network("GITHUB_OFFLINE", "Không thể kết nối GitHub", format!("{}", e), None))?;
        if !repo_resp.status().is_success() {
            return Err(map_github_error(repo_resp.status(), repo_resp.headers()));
        }
        let info: RepoInfoResp = repo_resp
            .json()
            .await
            .map_err(|e| AppError::internal(format!("Phản hồi metadata repo không hợp lệ: {}", e)))?;
        info.default_branch
    };

    let inspect_target = if source.path.trim_matches('/').is_empty() {
        format!("https://github.com/{}/tree/{}", source.repo, resolved_branch)
    } else {
        format!(
            "https://github.com/{}/tree/{}/{}",
            source.repo,
            resolved_branch,
            source.path.trim_matches('/')
        )
    };
    let inspected = marketplace_inspect_url(db, &inspect_target, cfg.clone()).await?;

    if inspected.commit_sha != expected_commit {
        return Err(AppError::validation("Nguồn GitHub đã thay đổi. Hãy làm mới Marketplace và xem lại phiên bản mới."));
    }
    if inspected.risk == "blocked" {
        return Err(AppError::security_blocked("Không thể cập nhật", "Nguồn không đạt kiểm tra an toàn."));
    }
    download_checked(
        db,
        MarketplaceDownloadRequest {
            repo: source.repo,
            path: source.path,
            commit_sha: inspected.commit_sha,
            files: inspected.files,
            license: inspected.license,
            requirements: inspected.requirements,
            group_uuid: Some(existing.group_uuid),
            accept_review_risk,
            conflict_action: Some("replace".into()),
            git_ref: Some(resolved_branch),
            target_skill_uuid: Some(existing.skill_uuid),
        },
        cfg,
        Some(expected_hash),
    )
    .await
}

/// Prunes cached catalog entries older than 24 hours if cache exceeds 100 MiB (§8.1).
pub fn marketplace_prune_cache(db: &Database) -> AppResult<usize> {
    let conn = db.conn.lock().unwrap();
    let cutoff = (Utc::now() - chrono::Duration::hours(24)).to_rfc3339();
    let total_bytes: i64 = conn.query_row(
        "SELECT COALESCE(SUM(LENGTH(COALESCE(skill_md_cache, ''))), 0) FROM catalog_entries",
        [],
        |r| r.get(0),
    )?;
    if total_bytes > 100 * 1024 * 1024 {
        conn.execute("UPDATE catalog_repos SET etag=NULL,indexed_commit=NULL,entry_count=0 WHERE repo_id IN (SELECT repo_id FROM catalog_entries WHERE updated_at<?1)",params![cutoff])?;
        let deleted = conn.execute(
            "DELETE FROM catalog_entries WHERE updated_at < ?1",
            params![cutoff],
        )?;
        return Ok(deleted);
    }
    Ok(0)
}

#[cfg(test)]
mod category_tests {
    use super::category_for;

    #[test]
    fn metadata_and_cached_categories_follow_section_16_5() {
        assert_eq!(category_for(Some(" thiết kế "), "git prompt", None), "Thiết kế");
        assert_eq!(category_for(Some("invalid"), "code prompt", None), "Coding");
        assert_eq!(category_for(None, "content prompt", None), "Nội dung");
        assert_eq!(category_for(None, "prompt research", None), "Prompt AI");
        assert_eq!(category_for(None, "code", Some("Văn phòng")), "Văn phòng");
        assert_eq!(category_for(None, "", Some("invalid")), "Khác");
    }
}

#[cfg(test)]
mod review_regressions {
    use super::*;
    #[test]
    fn raw_segments_and_removed_cache() {
        let host = "https://raw.githubusercontent.com";
        let commit = "a".repeat(40);
        let url = github_raw_url(host, "qa/repo", &commit, "demo/a?#%.txt").unwrap();
        assert!(url.as_str().ends_with("demo/a%3F%23%25.txt"));
        assert!(github_raw_url(host, "qa/repo", "bad", "demo/SKILL.md").is_err());
        let tmp = tempfile::tempdir().unwrap();
        let db = Database::open(tmp.path()).unwrap();
        let repo = marketplace_add_repo(&db, "https://github.com/qa/repo").unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE catalog_repos SET etag='old',entry_count=5 WHERE repo_id=?1",
                params![repo.repo_id],
            )
            .unwrap();
        marketplace_remove_repo(&db, &repo.repo_id).unwrap();
        let restored = marketplace_add_repo(&db, "https://github.com/qa/repo").unwrap();
        assert!(db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT etag IS NULL AND entry_count=0 FROM catalog_repos WHERE repo_id=?1",
                params![restored.repo_id],
                |r| r.get::<_, bool>(0)
            )
            .unwrap());
    }
}
