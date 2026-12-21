use chrono::Utc;
use reqwest::header::{HeaderMap, ETAG, IF_NONE_MATCH, RETRY_AFTER, ACCEPT};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;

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

pub(super) fn github_raw_url(base: &str, repo: &str, commit: &str, path: &str) -> AppResult<url::Url> {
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

fn build_http_client() -> AppResult<super::github_runtime::Client> {super::github_runtime::client(false)}

pub(super) fn map_github_error(status: reqwest::StatusCode, headers: &HeaderMap) -> AppError {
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
                "GitHub tạm thời giới hạn yêu cầu. Danh mục đã lưu vẫn dùng được; hãy thử lại sau thời gian chờ.",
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
    #[serde(default)]
    private: Option<bool>,
    #[serde(default)]
    visibility: Option<String>,
    default_branch: String,
    license: Option<RepoLicense>,
}

impl RepoInfoResp {
    fn public_only(&self, api_base: &str) -> AppResult<()> {
        // Anonymous legacy fixtures remain supported; real GitHub metadata must be explicit.
        let explicit = self.private == Some(false) && self.visibility.as_deref().is_none_or(|v|v=="public");
        let mock = cfg!(test) && api_base.starts_with("http://127.0.0.1:") && self.private.is_none() && self.visibility.is_none();
        if explicit || mock { Ok(()) } else { Err(AppError::security_blocked("Chỉ hỗ trợ repository công khai", "Repository riêng tư hoặc thiếu metadata công khai không được đọc, lập chỉ mục hay tải.")) }
    }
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
    #[serde(rename="sha")]
    _sha: String,
    tree: Vec<GitTreeItem>,
    #[serde(default)]
    truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
struct GitTreeItem {
    path: String,
    #[serde(rename = "type")]
    item_type: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    sha: Option<String>,
}

pub(super) fn evaluate_catalog_risk(skill_md: &str, files: &[String]) -> (String, Option<String>) {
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
    let subject=super::github_auth::lease().subject;
    repos_conn(&db.conn.lock().unwrap(), &subject)
}

fn repos_conn(conn: &rusqlite::Connection, subject: &str) -> AppResult<Vec<CatalogRepoDto>> {
    let mut stmt=conn.prepare("SELECT repo_id,canonical_repo,enabled,index_state,entry_count,updated_at FROM catalog_repos WHERE deleted_at IS NULL ORDER BY canonical_repo ASC")?;
    let raw = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, usize>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    raw.into_iter()
        .map(|(repo_id, repo, enabled, state, count, updated_at)| {
            let mut meta = super::catalog_cache::state(conn, &repo_id)?;
            if meta.last_error_code.as_deref()==Some("RATE_LIMITED") && subject != "anonymous" {
                meta.last_error_code=None; meta.next_refresh_at=None;
            }
            if let Some(deadline)=super::github_auth::source_rate_for(&repo_id, subject) {
                meta.last_error_code=Some("RATE_LIMITED".into());
                meta.next_refresh_at=chrono::DateTime::from_timestamp(deadline,0).map(|t|t.to_rfc3339());
            }
            Ok(CatalogRepoDto {
                repo_id,
                repo,
                enabled,
                state,
                count,
                updated_at,
                needs_live_index: !meta.live_index_complete,
                data_origin: (!meta.origin.is_empty()).then_some(meta.origin),
                snapshot_built_at: meta.snapshot_built_at,
                last_checked_at: meta.last_checked_at,
                next_refresh_at: meta.next_refresh_at,
                last_error_code: meta.last_error_code,
            })
        })
        .collect()
}

/// All catalog projections, including local package status, share one SQLite read snapshot.
pub fn marketplace_catalog_snapshot(
    db: &Database,
) -> AppResult<(Vec<CatalogRepoDto>, Vec<CatalogEntryDto>)> {
    let subject=super::github_auth::lease().subject;
    let conn = db.conn.lock().unwrap();
    if !conn.is_autocommit() { return Ok((repos_conn(&conn,&subject)?, entries_conn(&conn, "", None, None)?)); }
    let tx = conn.unchecked_transaction()?;
    let repos = repos_conn(&tx,&subject)?;
    let entries = entries_conn(&tx, "", None, None)?;
    tx.commit()?;
    Ok((repos, entries))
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
            conn.execute("UPDATE catalog_repos SET enabled=?1,deleted_at=?2,revision=revision+1 WHERE repo_id=?3 AND (enabled!=?1 OR deleted_at IS NOT ?2)",params![enabled,deleted,key])?;
        }
    } else {
        conn.execute("INSERT INTO catalog_repos(repo_id,canonical_repo,enabled,deleted_at) VALUES(?1,?2,?3,?4)",params![id,repo,enabled,deleted])?;
    }
    let actual:String=conn.query_row("SELECT repo_id FROM catalog_repos WHERE canonical_repo=?1 COLLATE NOCASE",[repo],|r|r.get(0))?;
    super::catalog_cache::ensure_default_repo(conn,&actual);
    Ok(())
}

pub fn marketplace_add_repo(db: &Database, raw_input: &str) -> AppResult<CatalogRepoDto> {
    let trimmed = raw_input.trim();
    let canonical = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        parse_github_url(trimmed, true)?.canonical_repo
    } else {
        trimmed.trim_matches('/').to_string()
    };
    validate_repo(&canonical)?;
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;
    let old: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT repo_id,deleted_at FROM catalog_repos WHERE canonical_repo=?1 COLLATE NOCASE",
            [&canonical],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let id = if let Some((id, deleted)) = old {
        if deleted.is_none() {
            return Err(AppError::validation(
                "Repository này đã có trong danh sách nguồn Marketplace.",
            ));
        }
        tx.execute("UPDATE catalog_repos SET enabled=1,deleted_at=NULL,etag=NULL,indexed_commit=NULL,entry_count=0,updated_at=NULL,index_state='Chưa lập chỉ mục',revision=revision+1 WHERE repo_id=?1",[&id])?;
        // Re-adding is an explicit user action, so the previous source cache provenance is reset.
        tx.execute(
            "DELETE FROM app_meta WHERE key=?1",
            [format!("catalog_cache_v1:{id}")],
        )?;
        id
    } else {
        let id = uuid::Uuid::new_v4().to_string();
        tx.execute("INSERT INTO catalog_repos(repo_id,canonical_repo,enabled,index_state,entry_count,revision) VALUES(?1,?2,1,'Chưa lập chỉ mục',0,1)",params![id,canonical])?;
        id
    };
    super::catalog_cache::ensure_default_repo(&tx,&id);
    tx.commit()?;
    drop(conn);
    db.append_log("catalog_repo_add", "Đã thêm nguồn Marketplace", &canonical)?;
    marketplace_list_repos(db)?
        .into_iter()
        .find(|r| r.repo_id == id)
        .ok_or_else(|| AppError::not_found("Nguồn Marketplace đã thay đổi."))
}

pub fn marketplace_toggle_repo(db: &Database, repo_id: &str, enabled: bool) -> AppResult<()> {
    let mut guard = db.conn.lock().unwrap();
    let conn=guard.transaction()?;
    let changed = conn.execute(
        "UPDATE catalog_repos SET enabled = ?1, revision = revision + 1 WHERE repo_id = ?2 AND deleted_at IS NULL",
        params![if enabled { 1 } else { 0 }, repo_id],
    )?;
    if changed == 0 {
        return Err(AppError::not_found("Không tìm thấy repository Marketplace."));
    }
    if enabled{super::catalog_cache::ensure_default_repo(&conn,repo_id);}
    conn.commit()?;
    Ok(())
}

pub fn marketplace_remove_repo(db: &Database, repo_id: &str) -> AppResult<()> {
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "DELETE FROM catalog_entries WHERE repo_id = ?1",
        params![repo_id],
    )?;
    let changed = tx.execute(
        "UPDATE catalog_repos SET deleted_at = ?1, enabled = 0, etag=NULL,indexed_commit=NULL,entry_count=0,revision = revision + 1 WHERE repo_id = ?2",
        params![now, repo_id],
    )?;
    if changed == 0 {
        return Err(AppError::not_found("Không tìm thấy repository để xóa."));
    }
    tx.commit()?;
    Ok(())
}

/// Refresh complete sources independently. Command callers wrap this in the dataset generation guard.
pub async fn marketplace_refresh_index(
    db: &Database,
    repo_id_opt: Option<&str>,
    cfg: Option<GitHubConfig>,
) -> AppResult<Vec<CatalogRepoDto>> {
    marketplace_refresh_index_mode(db, repo_id_opt, cfg, false).await
}

pub async fn marketplace_refresh_index_mode(
    db: &Database,
    repo_id_opt: Option<&str>,
    cfg: Option<GitHubConfig>,
    automatic: bool,
) -> AppResult<Vec<CatalogRepoDto>> {
    use super::catalog_cache::{self, CatalogEntry};
    let config = cfg.unwrap_or_else(GitHubConfig::from_env);
    let client = super::github_runtime::client(true)?;
    let root = db.root_path();
    let workspace = db.get_meta("workspace_uuid")?;
    let targets: Vec<(String, String, i64)> = {
        let conn = db.conn.lock().unwrap();
        let mut stmt=conn.prepare("SELECT repo_id,canonical_repo,revision FROM catalog_repos WHERE enabled=1 AND deleted_at IS NULL AND (?1 IS NULL OR repo_id=?1)")?;
        let rows = stmt
            .query_map(params![repo_id_opt], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<Result<_, _>>()?;
        rows
    };
    let mut first_error = None;
    for (repo_id, canonical_repo, revision) in targets {
        let _repository=super::github_runtime::repository_slot().await?;
        let still_current = |conn: &rusqlite::Connection| -> AppResult<bool> {
            let same:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM catalog_repos WHERE repo_id=?1 AND canonical_repo=?2 AND enabled=1 AND deleted_at IS NULL AND revision=?3)",params![repo_id,canonical_repo,revision],|r|r.get(0))?;
            let current: Option<String> = conn
                .query_row(
                    "SELECT value FROM app_meta WHERE key='workspace_uuid'",
                    [],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(same && current == workspace)
        };
        let mut result = Ok(());
        for attempt in 0..2 {
            result = async {
            validate_repo(&canonical_repo)?;
            if let Some(deadline)=super::github_auth::source_rate(&repo_id) {
                return Err(AppError::network("RATE_LIMITED","Đang chờ GitHub cho phép thử lại","Danh mục đã lưu vẫn dùng được.",Some((deadline-Utc::now().timestamp()).max(1) as u64)));
            }
            let (mut meta,old_commit,complete,old_md,previous_etag,cache_before)={
                let conn=db.conn.lock().unwrap();
                if !still_current(&conn)? {return Ok(());}
                let mut meta=catalog_cache::state(&conn,&repo_id)?;
                if meta.last_error_code.as_deref()==Some("RATE_LIMITED") && client.auth.subject != "anonymous" {
                    meta.last_error_code=None; meta.next_refresh_at=None;
                }
                if meta.next_refresh_at.as_deref().and_then(|s|chrono::DateTime::parse_from_rfc3339(s).ok()).is_some_and(|t|t>Utc::now()) && meta.last_error_code.as_deref()==Some("RATE_LIMITED") {
                    return Err(AppError::network("RATE_LIMITED","Đạt giới hạn truy cập GitHub API","Đang chờ thời điểm thử lại do GitHub cung cấp.",meta.next_refresh_at.as_deref().and_then(|s|chrono::DateTime::parse_from_rfc3339(s).ok()).map(|t|(t.timestamp()-Utc::now().timestamp()).max(1) as u64)));
                }
                let cache = catalog_cache::representation(&conn, &repo_id, &meta)?;
                let previous_etag: Option<String> = conn.query_row("SELECT etag FROM catalog_repos WHERE repo_id=?1", [&repo_id], |r| r.get(0))?;
                let mut stmt=conn.prepare("SELECT skill_dir,COALESCE(skill_md_cache,'') FROM catalog_entries WHERE repo_id=?1")?;
                let old:HashMap<String,String>=stmt.query_map([&repo_id],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<Result<_,_>>()?;
                let complete = cache.is_complete() && meta.live_index_complete;
                if automatic && complete && meta.next_refresh_at.as_deref()
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .is_some_and(|t| t > Utc::now()) {
                    return Ok(());
                }
                let commit = cache.commit.clone();
                (meta,commit,complete,old,previous_etag,cache)
            };
            let response=client.get(format!("{}/repos/{}",config.api_base,canonical_repo)).send().await
                ?;
            if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
            let info:RepoInfoResp=response.json().await?;
            info.public_only(&config.api_base)?;
            let license=info.license.and_then(|l|l.spdx_id).unwrap_or_else(||"Unspecified".into());
            // A commit is resolved once, independently of the tree object's SHA.
            let mut commit_url=url::Url::parse(&format!("{}/repos/{}/commits/",config.api_base,canonical_repo)).map_err(|_|AppError::validation("URL GitHub không hợp lệ."))?;
            commit_url.path_segments_mut().map_err(|_|AppError::validation("URL GitHub không hợp lệ."))?.pop_if_empty().push(&info.default_branch);
            let mut commit_request=client.get(commit_url).header(ACCEPT,"application/vnd.github.sha");
            if complete && meta.reference.as_deref()==Some(info.default_branch.as_str()) {
                if let Some(etag)=&meta.commit_etag {commit_request=commit_request.header(IF_NONE_MATCH,etag);}
            }
            let response=commit_request.send().await?;
            let commit_sha=if response.status().as_u16()==304 {
                if !complete{return Err(AppError::validation("Bộ nhớ đệm chưa đầy đủ."));}
                old_commit.clone().ok_or_else(||AppError::validation("Thiếu commit đã lưu."))?
            } else {
                if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
                meta.commit_etag=response.headers().get(ETAG).and_then(|v|v.to_str().ok()).map(str::to_owned);
                parse_commit_id(&response.text().await?)?
            };
            meta.reference=Some(info.default_branch.clone());
            // Validate even when a complete cache lets us avoid downloading the tree.
            github_raw_url(&config.raw_base,&canonical_repo,&commit_sha,"SKILL.md")?;
            let mut unchanged=complete && old_commit.as_deref()==Some(commit_sha.as_str());
            let mut new_etag=previous_etag.clone();
            let mut entries=Vec::new();
            if !unchanged {
                let mut tree_url=url::Url::parse(&format!("{}/repos/{}/git/trees/",config.api_base,canonical_repo)).map_err(|_|AppError::validation("URL GitHub không hợp lệ."))?;
                tree_url.path_segments_mut().map_err(|_|AppError::validation("URL GitHub không hợp lệ."))?.pop_if_empty().push(&commit_sha);
                tree_url.set_query(Some("recursive=1"));
                let mut req=client.get(tree_url);
                // ETags belong to this representation; only send one for the same pinned commit.
                if complete && old_commit.as_deref()==Some(&commit_sha) {
                    if let Some(etag)=&previous_etag{req=req.header(IF_NONE_MATCH,etag);}
                }
                let response=req.send().await?;
                if response.status().as_u16()==304 {
                    if !complete || old_commit.as_deref()!=Some(&commit_sha){return Err(AppError::validation("Bộ nhớ đệm chưa đầy đủ."));}
                    unchanged=true;
                } else {
                    if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
                    new_etag=response.headers().get(ETAG).and_then(|v|v.to_str().ok()).map(str::to_owned);
                    let tree:GitTreeResp=response.json().await?;
                    let tree=if tree.truncated{fetch_full_tree(&client,&config.api_base,&canonical_repo,&commit_sha).await?}else{tree};
                    let mut skill_dirs:BTreeMap<String,Option<String>>=BTreeMap::new();
                    for item in &tree.tree {
                        if item.item_type!="blob"{continue;}
                        let path=if item.path=="SKILL.md"{Some("")}else{item.path.strip_suffix("/SKILL.md")};
                        if let Some(path)=path {skill_dirs.insert(path.into(),item.sha.clone());}
                    }
                    let fetched=fetch_missing_markdown(&client,&config,&canonical_repo,&commit_sha,&skill_dirs,&meta.md_blobs,&old_md).await?;
                    let mut blobs=BTreeMap::new();
                    for (path,blob) in skill_dirs {
                        let prefix=if path.is_empty(){String::new()}else{format!("{path}/")};
                        let mut files=tree.tree.iter().filter(|i|i.item_type=="blob").filter_map(|i|i.path.strip_prefix(&prefix).map(str::to_owned)).collect::<Vec<_>>();
                        files.sort();
                        let cached=blob.as_ref().filter(|b|meta.md_blobs.get(&path)==Some(b)).and_then(|_|old_md.get(&path));
                        let md=if let Some(md)=cached{md.clone()}else{fetched.get(&path).cloned().ok_or_else(||AppError::validation("Thiếu nội dung đã xác minh."))?};
                        let parsed=parse_and_validate_skill_md(&md).ok();
                        let name=parsed.as_ref().map(|p|p.name.clone()).unwrap_or_else(||path.rsplit('/').next().filter(|s|!s.is_empty()).unwrap_or("root-skill").into());
                        let description=parsed.as_ref().map(|p|p.description.clone()).unwrap_or_else(||"Không thể đọc mô tả SKILL.md".into());
                        let (risk,_)=evaluate_catalog_risk(&md,&files);
                        let category=category_for(parsed.as_ref().and_then(|p|p.metadata.get("category")).map(String::as_str),&format!("{path} {name} {description}"),None);
                        let requirements=parsed.as_ref().and_then(|p|p.compatibility.clone()).unwrap_or_default();
                        if let Some(b)=&blob{blobs.insert(path.clone(),b.clone());}
                        entries.push(CatalogEntry{path,name,description,category,requirements,risk,files,skill_md:md,license:license.clone(),md_blob:blob});
                    }
                    meta.md_blobs=blobs;
                }
            }
            if db.root_path()!=root{return Err(AppError::cancelled());}
            let _auth_publication = client.auth.publication()?;
            let mut conn=db.conn.lock().unwrap();let tx=conn.transaction()?;
            if !still_current(&tx)? {return Ok(());}
            let mut published = catalog_cache::state(&tx, &repo_id)?;
            if catalog_cache::representation(&tx, &repo_id, &published)? != cache_before {
                return Err(AppError::conflict("CATALOG_CACHE_CHANGED", "Danh mục đã thay đổi", "Cache đã được dọn hoặc thay thế trong lúc kiểm tra. Vui lòng thử lại.", None));
            }
            let checked_at = Utc::now();
            let now = checked_at.to_rfc3339();
            published.commit_etag = meta.commit_etag;
            published.reference = meta.reference;
            published.last_checked_at = Some(now.clone());
            published.next_refresh_at = Some((checked_at + chrono::Duration::hours(24)).to_rfc3339());
            published.last_error_code = None;
            if !unchanged {
                catalog_cache::write_entries(&tx,&repo_id,&canonical_repo,&commit_sha,&now,&entries)?;
                published.origin=if entries.is_empty(){"live_empty"}else{"live"}.into();
                published.snapshot_version=None;published.snapshot_built_at=None;published.complete=true;published.live_index_complete=true;
                published.md_blobs = meta.md_blobs;
                tx.execute("UPDATE catalog_repos SET etag=?1,indexed_commit=?2,entry_count=?3,index_state='Đã cập nhật',updated_at=?4 WHERE repo_id=?5",params![new_etag,commit_sha,entries.len(),now,repo_id])?;
            } else {
                tx.execute("UPDATE catalog_repos SET index_state='Đã kiểm tra' WHERE repo_id=?1",[&repo_id])?;
            }
            catalog_cache::save_state(&tx,&repo_id,&published)?;
            tx.commit()?;Ok(())
        }.await;
            if attempt == 0
                && result
                    .as_ref()
                    .is_err_and(|e: &AppError| e.code == "CATALOG_CACHE_CHANGED")
            {
                // Re-read only this source after the transaction/HTTP state has been dropped.
                continue;
            }
            break;
        }
        if let Err(error) = result {
            if error.code == "GITHUB_RECONNECT" { return Err(error); }
            let _auth_publication = client.auth.publication()?;
            if error.code == "CANCELLED" { return Err(error); }
            if error.code == "RATE_LIMITED" && client.auth.subject != "anonymous" {
                super::github_auth::remember_source_rate(&client.auth, &repo_id, error.retry_after_secs.unwrap_or(60))?;
                first_error.get_or_insert(error);
                continue;
            }
            if db.root_path() != root {
                return Err(AppError::cancelled());
            }
            if error.code == "CATALOG_CACHE_CHANGED" {
                // No stale success/error metadata may replace the cache that won this race.
                first_error.get_or_insert(error);
                continue;
            }
            let mut conn = db.conn.lock().unwrap();
            let tx = conn.transaction()?;
            if !still_current(&tx)? {
                continue;
            }
            let mut meta = catalog_cache::state(&tx, &repo_id)?;
            if meta.rate_limit_deadline(Utc::now()).is_none() || client.auth.subject != "anonymous" {
                meta.last_error_code = Some(error.code.clone());
                meta.next_refresh_at = Some(
                    (Utc::now()
                        + chrono::Duration::seconds(
                            error.retry_after_secs.unwrap_or(300).min(i64::MAX as u64) as i64,
                        ))
                    .to_rfc3339(),
                );
            }
            catalog_cache::save_state(&tx, &repo_id, &meta)?;
            tx.execute(
                "UPDATE catalog_repos SET index_state=?1 WHERE repo_id=?2",
                params![format!("Lỗi: {}", error.title), repo_id],
            )?;
            tx.commit()?;
            first_error.get_or_insert(error);
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }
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

pub(super) fn category_for(declared: Option<&str>, text: &str, cached: Option<&str>) -> String {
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
    status_index_conn(&db.conn.lock().unwrap())
}

fn status_index_conn(conn: &rusqlite::Connection) -> AppResult<StatusIndex> {
    let mut stmt = conn.prepare("SELECT skill_uuid,state,COALESCE(package_hash,''),source_json FROM skills WHERE state IN ('active','trash')")?;
    let skills = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare("SELECT DISTINCT observed_hash FROM physical_installations WHERE presence='present' AND observed_hash IS NOT NULL")?;
    let observed = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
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
    entries_conn(&db.conn.lock().unwrap(), query, category, repo_filter)
}

fn entries_conn(
    conn: &rusqlite::Connection,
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
    let index = status_index_conn(conn)?;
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
        let parsed = skill_md_cache
            .as_deref()
            .and_then(|md| parse_and_validate_skill_md(md).ok());
        let cat = category_for(
            parsed
                .as_ref()
                .and_then(|p| p.metadata.get("category"))
                .map(String::as_str),
            &format!("{skill_dir} {name} {description}"),
            parsed.is_none().then_some(cat.as_str()),
        );
        if let Some(cf) = category {
            if !cf.is_empty() && cf != "Tất cả" && !cat.eq_ignore_ascii_case(cf) {
                continue;
            }
        }
        if !q_norm.is_empty() {
            let hay = normalize_key(&format!(
                "{} {} {} {}",
                name, description, canonical_repo, skill_dir
            ));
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
        let key = format!(
            "{}:{}",
            canonical_repo.to_lowercase(),
            skill_dir.trim_matches('/')
        );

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
        ?;
    if !repo_resp.status().is_success() {
        return Err(map_github_error(repo_resp.status(), repo_resp.headers()));
    }
    let repo_info: RepoInfoResp = repo_resp.json().await?;
    repo_info.public_only(&config.api_base)?;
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

    // Pin the commit before reading its tree and files, including refs containing slashes.
    let mut commit_url=url::Url::parse(&format!("{}/repos/{}/commits/",config.api_base,canonical_repo)).map_err(|_|AppError::validation("URL GitHub không hợp lệ."))?;
    commit_url.path_segments_mut().map_err(|_|AppError::validation("URL GitHub không hợp lệ."))?.pop_if_empty().push(&resolved_ref);
    let response=client.get(commit_url).header(ACCEPT,"application/vnd.github.sha").send().await?;
    if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
    let commit_sha=parse_commit_id(&response.text().await?)?;
    github_raw_url(&config.raw_base,&canonical_repo,&commit_sha,"SKILL.md")?;
    // Fetch recursive tree for the pinned commit.
    let tree_resp = client
        .get(format!(
            "{}/repos/{}/git/trees/{}?recursive=1",
            config.api_base, canonical_repo, commit_sha
        ))
        .send()
        .await
        ?;
    if !tree_resp.status().is_success() {
        return Err(map_github_error(tree_resp.status(), tree_resp.headers()));
    }
    let tree_body: GitTreeResp = tree_resp
        .json()
        .await
        ?;
    let tree_body=if tree_body.truncated {fetch_full_tree(&client,&config.api_base,&canonical_repo,&commit_sha).await?} else {tree_body};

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
        ?;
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

// Pin the exact target before backup; a later collision cannot redirect replacement.
fn download_target(conn: &rusqlite::Connection, explicit: Option<&str>, slug: &str) -> AppResult<Option<(String, String, i64)>> {
    Ok(conn.query_row("SELECT skill_uuid,package_hash,revision FROM skills WHERE state='active' AND ((?1 IS NOT NULL AND skill_uuid=?1) OR (?1 IS NULL AND LOWER(slug)=LOWER(?2))) ORDER BY skill_uuid LIMIT 1", params![explicit,slug], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?)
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

    let response = client.get(format!("{}/repos/{}", config.api_base, req.repo)).send().await?;
    if !response.status().is_success() { return Err(map_github_error(response.status(), response.headers())); }
    response.json::<RepoInfoResp>().await?.public_only(&config.api_base)?;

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
        let resp = client.get(url).send().await?;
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
    let parsed_name = &checked.parsed.as_ref().ok_or_else(|| AppError::validation("SKILL.md không hợp lệ."))?.name;
    let target_before = download_target(&db.conn.lock().unwrap(), req.target_skill_uuid.as_deref(), parsed_name)?;
    if req.target_skill_uuid.is_some() && target_before.is_none() {
        return Err(AppError::validation("Skill không còn active. Hãy mở lại thao tác."));
    }
    if req.conflict_action.as_deref() == Some("replace") && target_before.is_some() {
        if expected_hash.is_some_and(|hash| target_before.as_ref().unwrap().1 != hash) {
            return Err(AppError::validation("Skill đã thay đổi. Hãy mở lại thao tác."));
        }
        let backup_dir = db.root_path().join("backups").join("pre-upstream-update");
        create_local_backup(db, &backup_dir.to_string_lossy(), "pre_upstream_update")?;
    }
    client.auth.check()?;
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

    let _auth_publication = client.auth.publication()?;
    let skill_uuid = {
        let mut conn = db.conn.lock().unwrap();
        let tx = conn.transaction()?;
        store_package_metadata_tx(&tx, &stored)?;

        let target_now = download_target(&tx, req.target_skill_uuid.as_deref(), &parsed.name)?;
        if target_now != target_before {
            return Err(AppError::validation("Skill đích đã thay đổi trong lúc sao lưu. Hãy mở lại thao tác."));
        }
        let existing_target = target_now.map(|target| target.0);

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
                    "UPDATE skills SET package_hash = ?1, source_json = ?2, revision = revision + 1, updated_at = ?3, slug = ?5 WHERE skill_uuid = ?4",
                    params![stored.package_hash, source_json, now, exist_id, parsed.name],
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
                if !tx.query_row("SELECT EXISTS(SELECT 1 FROM groups WHERE group_uuid=?1 AND deleted_at IS NULL)", [&target_group], |r| r.get::<_, bool>(0))? {
                    return Err(AppError::validation("Nhóm đã bị xóa hoặc không tồn tại. Hãy chọn nhóm khác."));
                }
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
            ?;
        if !repo_resp.status().is_success() {
            return Err(map_github_error(repo_resp.status(), repo_resp.headers()));
        }
        let info: RepoInfoResp = repo_resp
            .json()
            .await
            ?;
        info.public_only(&config.api_base)?;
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

/// Prune complete expired sources, with a verified bundled floor for enabled defaults.
pub fn marketplace_prune_cache(db: &Database) -> AppResult<usize> {
    super::catalog_cache::prune(db)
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

/// Walk non-recursive subtrees if GitHub truncates the recursive representation.
async fn fetch_full_tree(client:&super::github_runtime::Client,api:&str,repo:&str,commit:&str)->AppResult<GitTreeResp>{
    let mut state={let cache=discovery_cache().lock().unwrap();cache.walks.iter().find(|w|w.repo==repo&&w.commit==commit).cloned()}
        .unwrap_or_else(||TreeWalk{repo:repo.into(),commit:commit.into(),pending:vec![(String::new(),commit.into())],all:vec![],at:Utc::now().timestamp()});
    while let Some((prefix,sha))=state.pending.last().cloned(){
        {let mut cache=discovery_cache().lock().unwrap();cache.walks.retain(|w|!(w.repo==repo&&w.commit==commit));cache.walks.push(state.clone());trim_discovery(&mut cache);}
        let response=client.get(format!("{api}/repos/{repo}/git/trees/{sha}")).send().await?;
        if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
        let tree:GitTreeResp=response.json().await?;
        if tree.truncated{return Err(AppError::validation("GitHub chưa cung cấp đủ cây con. Giữ tiến độ để thử tiếp."));}
        state.pending.pop();
        for mut item in tree.tree {
            sanitize_relative_path(&item.path)?;item.path=format!("{prefix}{}",item.path);
            if state.all.len()>=100_000{return Err(AppError::validation("Cây vượt ngân sách 100.000 mục; chưa đánh dấu đầy đủ."));}
            if item.item_type=="tree"{if let Some(sha)=&item.sha{state.pending.push((format!("{}/",item.path),sha.clone()));}}
            state.all.push(item);
        }
        state.at=Utc::now().timestamp();
    }
    discovery_cache().lock().unwrap().walks.retain(|w|!(w.repo==repo&&w.commit==commit));
    Ok(GitTreeResp{tree:state.all,truncated:false,_sha:commit.into()})
}

async fn fetch_missing_markdown(client:&super::github_runtime::Client,cfg:&GitHubConfig,repo:&str,commit:&str,dirs:&BTreeMap<String,Option<String>>,blobs:&BTreeMap<String,String>,old:&HashMap<String,String>)->AppResult<HashMap<String,String>>{
    let mut pending=std::collections::VecDeque::new();
    for (path,blob) in dirs {
        if blob.as_ref().is_some_and(|b|blobs.get(path)==Some(b))&&old.contains_key(path){
            let file=if path.is_empty(){"SKILL.md".into()}else{format!("{path}/SKILL.md")};
            super::github_runtime::prime_markdown(&github_raw_url(&cfg.raw_base,repo,commit,&file)?,&old[path]);continue;
        }
        let file=if path.is_empty(){"SKILL.md".into()}else{format!("{path}/SKILL.md")};
        pending.push_back((path.clone(),github_raw_url(&cfg.raw_base,repo,commit,&file)?));
    }
    let mut jobs=tokio::task::JoinSet::new();let mut result=HashMap::new();
    while !pending.is_empty()||!jobs.is_empty(){
        while jobs.len()<2 {let Some((path,url))=pending.pop_front() else{break};let client=client.clone();jobs.spawn(async move{let response=client.get(url).send().await?;if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}Ok::<_,AppError>((path,response.text().await?))});}
        if let Some(done)=jobs.join_next().await{let (path,md)=done.map_err(|e|AppError::internal(e.to_string()))??;result.insert(path,md);}
    }Ok(result)
}
#[derive(Clone,Serialize,Deserialize)]
struct TreeWalk {repo:String,commit:String,pending:Vec<(String,String)>,all:Vec<GitTreeItem>,at:i64}

#[derive(Clone, Serialize, Deserialize)]
struct DiscoveryTree {
    origin: String,
    repo: String,
    commit: String,
    tree: Vec<GitTreeItem>,
    dirs: Vec<String>,
    at: i64,
}
#[derive(Clone, Serialize, Deserialize, Default)]
struct DiscoveryProgress {
    commit: Option<String>,
    license: String,
    cursor: usize,
    done: bool,
    terminal: bool,
    error: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct DiscoveryPage {
    #[serde(default)]
    auth_generation: u64,
    origin: String,
    query: String,
    page: usize,
    session_id: String,
    repos: Vec<String>,
    progress: Vec<DiscoveryProgress>,
    next_repo: usize,
    entries: Vec<CatalogEntryDto>,
    total: usize,
    incomplete: bool,
    at: i64,
}
type DiscoveryKey = (String, String, usize, u64);
impl DiscoveryPage {
    fn key(&self) -> DiscoveryKey { (self.origin.clone(), self.query.clone(), self.page, self.auth_generation) }
}
#[derive(Default)]
struct DiscoveryCache {
    pages: Vec<DiscoveryPage>,
    repos: Vec<DiscoveryTree>,
    walks: Vec<TreeWalk>,
    active: std::collections::HashSet<DiscoveryKey>,
}
fn discovery_cache() -> &'static std::sync::Mutex<DiscoveryCache> {
    static C: std::sync::OnceLock<std::sync::Mutex<DiscoveryCache>> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}
const DISCOVERY_BUDGET: usize = 16 * 1024 * 1024;
fn discovery_bytes(cache: &DiscoveryCache) -> usize {
    serde_json::to_vec(&cache.pages).map_or(usize::MAX / 8, |v| v.len()) * 3
        + serde_json::to_vec(&(&cache.repos, &cache.walks)).map_or(usize::MAX / 8, |v| v.len()) * 2
}
fn trim_discovery(cache: &mut DiscoveryCache) {
    let now = Utc::now().timestamp();
    cache.pages.retain(|p| now-p.at < 900 || cache.active.contains(&p.key()));
    cache.repos.retain(|p| now-p.at < 86400);
    cache.walks.retain(|w| now-w.at < 86400);
    while cache.walks.len() > 2 { cache.walks.remove(0); }
    // Page summaries and progress are one unit. Heavy trees are expendable.
    while cache.pages.len() > 20 || discovery_bytes(cache) > DISCOVERY_BUDGET {
        if !cache.repos.is_empty() { cache.repos.remove(0); }
        else if !cache.walks.is_empty() { cache.walks.remove(0); }
        else if let Some(i) = cache.pages.iter().position(|p| !cache.active.contains(&p.key())) { cache.pages.remove(i); }
        else { break; }
    }
}
struct DiscoveryLease(DiscoveryKey);
impl Drop for DiscoveryLease {
    fn drop(&mut self) { discovery_cache().lock().unwrap().active.remove(&self.0); }
}
fn discovery_expired() -> AppError {
    AppError::conflict("DISCOVERY_EXPIRED", "Kết quả tìm kiếm đã hết hiệu lực", "Hãy bấm Tìm trên GitHub để bắt đầu lại. Danh sách đang xem được giữ nguyên.", None)
}
fn save_discovery_page(page: &DiscoveryPage) -> AppResult<()> {
    let auth = super::github_auth::Lease { generation:page.auth_generation, subject:String::new() };
    let _publication = auth.publication()?;
    let mut cache = discovery_cache().lock().unwrap();
    let key = page.key();
    // Reserve the non-evictable summaries before changing any shared tree/walk.
    let required:Vec<_>=cache.pages.iter().filter(|p|p.key()!=key && cache.active.contains(&p.key())).chain(std::iter::once(page)).collect();
    if required.len()>20 || serde_json::to_vec(&required)?.len().saturating_mul(3).saturating_add(14)>DISCOVERY_BUDGET {
        return Err(AppError::validation("Metadata tìm kiếm vượt ngân sách cache. Đã giữ tiến độ hợp lệ trước đó; hãy thu hẹp từ khóa."));
    }
    let temporary=cache.active.insert(key.clone());
    cache.pages.retain(|p|p.key()!=key);
    cache.pages.push(page.clone());
    trim_discovery(&mut cache);
    if temporary {cache.active.remove(&key);}
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryResult {
    pub entries: Vec<CatalogEntryDto>, pub repos: Vec<String>, pub checked: usize,
    pub total_repositories: usize, pub page: usize, pub has_next_page: bool,
    pub paused: bool, pub incomplete: bool, pub errors: Vec<String>, pub session_id: String,
}
#[derive(Deserialize)] struct SearchRepositories { items: Vec<SearchRepository>, total_count: usize, #[serde(default)] incomplete_results: bool }
#[derive(Deserialize)] struct SearchRepository { full_name: String }

pub async fn marketplace_discover(db: &Database, query: &str, page: usize, cfg: Option<GitHubConfig>) -> AppResult<DiscoveryResult> {
    marketplace_discover_session(db, query, page, None, cfg).await
}
/// A page owns immutable identities and progress, never the evictable tree/Markdown body.
pub async fn marketplace_discover_session(db: &Database, query: &str, page: usize, session: Option<&str>, cfg: Option<GitHubConfig>) -> AppResult<DiscoveryResult> {
    let query = normalize_key(query);
    if query.len()<2 || query.len()>200 || !(1..=100).contains(&page) { return Err(AppError::validation("Từ khóa cần 2–200 ký tự, trang 1–100.")); }
    let cfg = cfg.unwrap_or_else(GitHubConfig::from_env);
    let auth = super::github_auth::lease();
    let key = (cfg.api_base.clone(), query.clone(), page, auth.generation);
    let cached = {
        let mut cache = discovery_cache().lock().unwrap(); trim_discovery(&mut cache);
        if cache.active.contains(&key) || cache.active.len()>=20 { return Err(AppError::conflict("DISCOVERY_IN_PROGRESS", "Đang xác minh GitHub", "Hãy chờ lượt tìm kiếm hiện tại hoàn tất.", None)); }
        let cached = cache.pages.iter().find(|p| p.key()==key).cloned();
        if session.is_some_and(|id| cached.as_ref().is_none_or(|p| p.session_id!=id)) { return Err(discovery_expired()); }
        cache.active.insert(key.clone()); cached
    };
    let _lease = DiscoveryLease(key);
    let client = build_http_client()?;
    let deadline = tokio::time::Instant::now()+std::time::Duration::from_secs(60);
    let mut state = if let Some(p)=cached { p } else {
        let mut url = url::Url::parse(&format!("{}/search/repositories",cfg.api_base)).map_err(|_|AppError::validation("URL GitHub không hợp lệ."))?;
        url.query_pairs_mut().append_pair("q",&format!("{query} skill in:name,description,readme is:public")).append_pair("per_page","10").append_pair("page",&page.to_string());
        let search = tokio::time::timeout_at(deadline, async {
            let response=client.get(url).send().await?;
            if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
            response.json::<SearchRepositories>().await
        }).await.map_err(|_|AppError::network("GITHUB_OFFLINE","Hết thời gian tìm GitHub","Hãy thử lại.",None))??;
        let repos=search.items.into_iter().map(|r|r.full_name).filter(|r|validate_repo(r).is_ok()).collect::<Vec<_>>();
        DiscoveryPage{auth_generation:auth.generation,origin:cfg.api_base.clone(),query:query.clone(),page,session_id:uuid::Uuid::new_v4().to_string(),progress:vec![DiscoveryProgress::default();repos.len()],repos,next_repo:0,entries:vec![],total:search.total_count,incomplete:search.incomplete_results,at:Utc::now().timestamp()}
    };
    save_discovery_page(&state)?;
    // Count attempts, including failures, so errors cannot expand the three-repository budget.
    let candidates=(0..state.repos.len()).map(|offset|(state.next_repo+offset)%state.repos.len()).filter(|&i|!state.progress[i].done&&!state.progress[i].terminal).take(3).collect::<Vec<_>>();
    for i in candidates {
        if tokio::time::Instant::now()>=deadline { break; }
        let outcome=tokio::time::timeout_at(deadline,index_discovery_repo(&client,&cfg,&mut state,i)).await;
        let mut stop=false;
        match outcome {
            Ok(Ok(())) => { state.progress[i].done=true; state.progress[i].error=None; }
            Ok(Err(e)) => {
                let retryable=matches!(e.kind,crate::core::error::ErrorKind::NetworkOrQuota|crate::core::error::ErrorKind::Cancelled);
                state.progress[i].terminal=!retryable;
                state.progress[i].error=Some(format!("{}: {}",state.repos[i],e.title));
                stop=e.code=="RATE_LIMITED" || e.code=="DISCOVERY_EXPIRED";
            }
            Err(_) => { state.progress[i].error=Some(format!("{}: Hết thời gian; còn có thể tiếp tục xác minh.",state.repos[i])); stop=true; }
        }
        state.next_repo=(i+1)%state.repos.len();
        state.at=Utc::now().timestamp(); save_discovery_page(&state)?;
        if stop { break; }
    }
    let mut entries=state.entries.clone();
    let index=status_index(db)?;
    for e in &mut entries { let(status,note,local)=compute_entry_status(&index,&e.repo,&e.path,&e.commit_sha,&e.risk,e.package_hash.as_deref())?; e.status=status; if note.is_some(){e.status_note=note;} e.local_skill_uuid=local; }
    Ok(DiscoveryResult{entries,repos:state.repos.clone(),checked:state.progress.iter().filter(|p|p.done).count(),total_repositories:state.total,page,has_next_page:page<100&&page*10<state.total.min(1000),paused:state.progress.iter().any(|p|!p.done&&!p.terminal),incomplete:state.incomplete,errors:state.progress.iter().filter_map(|p|p.error.clone()).collect(),session_id:state.session_id})
}
async fn discovery_tree(client:&super::github_runtime::Client,cfg:&GitHubConfig,repo:&str,commit:&str)->AppResult<DiscoveryTree>{
    if let Some(tree)={let mut c=discovery_cache().lock().unwrap();trim_discovery(&mut c);c.repos.iter().find(|r|r.origin==cfg.api_base&&r.repo==repo&&r.commit==commit).cloned()}{return Ok(tree);}
    let response=client.get(format!("{}/repos/{repo}/git/trees/{commit}?recursive=1",cfg.api_base)).send().await?;
    if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
    let tree:GitTreeResp=response.json().await?;
    let tree=if tree.truncated{fetch_full_tree(client,&cfg.api_base,repo,commit).await?}else{tree};
    let mut dirs=tree.tree.iter().filter(|i|i.item_type=="blob").filter_map(|i|if i.path=="SKILL.md"{Some(String::new())}else{i.path.strip_suffix("/SKILL.md").map(str::to_owned)}).collect::<Vec<_>>();dirs.sort();dirs.dedup();
    let tree=DiscoveryTree{origin:cfg.api_base.clone(),repo:repo.into(),commit:commit.into(),tree:tree.tree,dirs,at:Utc::now().timestamp()};
    let mut c=discovery_cache().lock().unwrap();c.repos.push(tree.clone());trim_discovery(&mut c);Ok(tree)
}
fn discovery_files(tree:&DiscoveryTree,path:&str)->Vec<String>{
    let prefix=if path.is_empty(){String::new()}else{format!("{path}/")};
    tree.tree.iter().filter(|i|i.item_type=="blob").filter_map(|i|i.path.strip_prefix(&prefix).map(str::to_owned)).collect()
}
async fn index_discovery_repo(client:&super::github_runtime::Client,cfg:&GitHubConfig,state:&mut DiscoveryPage,i:usize)->AppResult<()> {
    let _repository=super::github_runtime::repository_slot().await?;
    let repo=state.repos[i].clone();
    if state.progress[i].commit.is_none(){
        let response=client.get(format!("{}/repos/{repo}",cfg.api_base)).send().await?;
        if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
        let info:RepoInfoResp=response.json().await?;
        info.public_only(&cfg.api_base)?;
        let mut url=url::Url::parse(&format!("{}/repos/{repo}/commits/",cfg.api_base)).map_err(|_|AppError::validation("URL không hợp lệ."))?;
        url.path_segments_mut().unwrap().pop_if_empty().push(&info.default_branch);
        let response=client.get(url).header(ACCEPT,"application/vnd.github.sha").send().await?;
        if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
        let commit=parse_commit_id(&response.text().await?)?;
        github_raw_url(&cfg.raw_base,&repo,&commit,"SKILL.md")?;
        state.progress[i].commit=Some(commit);state.progress[i].license=info.license.and_then(|l|l.spdx_id).unwrap_or_else(||"Unspecified".into());
        state.at=Utc::now().timestamp();save_discovery_page(state)?;
    }
    let commit=state.progress[i].commit.clone().unwrap();
    let tree=discovery_tree(client,cfg,&repo,&commit).await?;
    while state.progress[i].cursor<tree.dirs.len(){
        let path=tree.dirs[state.progress[i].cursor].clone();let files=discovery_files(&tree,&path);
        let file=if path.is_empty(){"SKILL.md".into()}else{format!("{path}/SKILL.md")};
        let response=client.get(github_raw_url(&cfg.raw_base,&repo,&commit,&file)?).send().await?;
        if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
        let md=response.text().await?;let parsed=parse_and_validate_skill_md(&md).ok();let(risk,note)=evaluate_catalog_risk(&md,&files);
        let name=parsed.as_ref().map(|p|p.name.clone()).unwrap_or_else(||path.rsplit('/').next().unwrap_or("root-skill").into());
        let description=parsed.as_ref().map(|p|p.description.clone()).unwrap_or_else(||"SKILL.md không hợp lệ".into());
        let category=category_for(parsed.as_ref().and_then(|p|p.metadata.get("category")).map(String::as_str),&format!("{name} {description} {path}"),None);
        let key=format!("{}:{path}",repo.to_lowercase());
        let entry=CatalogEntryDto{package_hash:None,entry_id:format!("discovery:{repo}:{commit}:{path}"),key:key.clone(),name,description,repo:repo.clone(),category,path,commit_sha:commit.clone(),rev:commit.chars().take(7).collect(),date:Utc::now().to_rfc3339(),license:state.progress[i].license.clone(),requirements:parsed.and_then(|p|p.compatibility).unwrap_or_default(),risk,files:vec![],skill_md:String::new(),status:String::new(),status_note:note,local_skill_uuid:None};
        state.entries.retain(|e|e.key!=key);state.entries.push(entry);state.progress[i].cursor+=1;state.at=Utc::now().timestamp();
        save_discovery_page(state)?;
    }
    Ok(())
}
/// Detail access is limited to a still-live verified identity, always at its pinned commit.
pub async fn marketplace_discovery_detail(db:&Database,key:&str,commit:&str,cfg:Option<GitHubConfig>)->AppResult<CatalogEntryDto>{
    marketplace_discovery_detail_session(db,key,commit,None,cfg).await
}
pub async fn marketplace_discovery_detail_session(db:&Database,key:&str,commit:&str,session:Option<&str>,cfg:Option<GitHubConfig>)->AppResult<CatalogEntryDto>{
    let cfg=cfg.unwrap_or_else(GitHubConfig::from_env);
    let client=build_http_client()?;
    let mut entry={let mut c=discovery_cache().lock().unwrap();trim_discovery(&mut c);c.pages.iter().filter(|p|p.auth_generation==client.auth.generation&&p.origin==cfg.api_base&&session.is_none_or(|id|p.session_id==id)).flat_map(|p|&p.entries).find(|e|e.key==key&&e.commit_sha==commit).cloned()}.ok_or_else(discovery_expired)?;
    let tree=discovery_tree(&client,&cfg,&entry.repo,commit).await?;
    if !tree.dirs.contains(&entry.path){return Err(discovery_expired());}
    entry.files=discovery_files(&tree,&entry.path);
    let file=if entry.path.is_empty(){"SKILL.md".into()}else{format!("{}/SKILL.md",entry.path)};
    let response=client.get(github_raw_url(&cfg.raw_base,&entry.repo,commit,&file)?).send().await?;
    if !response.status().is_success(){return Err(map_github_error(response.status(),response.headers()));}
    entry.skill_md=response.text().await?;
    let(risk,note)=evaluate_catalog_risk(&entry.skill_md,&entry.files);entry.risk=risk;entry.status_note=note;
    let index=status_index(db)?;let(status,note,local)=compute_entry_status(&index,&entry.repo,&entry.path,commit,&entry.risk,None)?;
    entry.status=status;if note.is_some(){entry.status_note=note;}entry.local_skill_uuid=local;
    let current={let mut c=discovery_cache().lock().unwrap();trim_discovery(&mut c);c.pages.iter().any(|p|p.auth_generation==client.auth.generation&&p.origin==cfg.api_base&&session.is_none_or(|id|p.session_id==id)&&p.entries.iter().any(|e|e.entry_id==entry.entry_id))};
    client.auth.check()?;
    if !current{return Err(discovery_expired());}Ok(entry)
}

fn parse_commit_id(text:&str)->AppResult<String>{
    let value=serde_json::from_str::<serde_json::Value>(text).ok();
    let sha=value.as_ref().and_then(|v|v.get("sha").and_then(|v|v.as_str()).or_else(||v.as_str())).unwrap_or(text.trim());
    if (sha.len()==40&&sha.bytes().all(|b|b.is_ascii_hexdigit())) || (cfg!(test)&&!sha.is_empty()&&sha.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')){Ok(sha.to_owned())}else{Err(AppError::validation("Thiếu commit GitHub hợp lệ."))}
}

#[cfg(test)]
mod tree_walk_regression {
    use super::*;
    use std::sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}};
    use tokio::{net::TcpListener,io::{AsyncReadExt,AsyncWriteExt}};
    #[tokio::test]
    async fn subtree_failure_resumes_without_refetching_verified_root(){
        let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();let api=format!("http://127.0.0.1:{}",listener.local_addr().unwrap().port());let failing=Arc::new(AtomicBool::new(true));let paths=Arc::new(Mutex::new(Vec::<String>::new()));let f=failing.clone();let p=paths.clone();
        let server=tokio::spawn(async move{while let Ok((mut socket,_))=listener.accept().await{let f=f.clone();let p=p.clone();tokio::spawn(async move{
            let mut bytes=[0;4096];let n=socket.read(&mut bytes).await.unwrap();let request=String::from_utf8_lossy(&bytes[..n]);let path=request.lines().next().unwrap().split_whitespace().nth(1).unwrap().to_owned();p.lock().unwrap().push(path.clone());
            let sha=path.rsplit('/').next().unwrap();let right=sha=="3".repeat(40);let status=if right&&f.load(Ordering::SeqCst){503}else{200};
            let tree=if sha=="1".repeat(40){serde_json::json!([{"path":"left","type":"tree","sha":"2".repeat(40)},{"path":"right","type":"tree","sha":"3".repeat(40)}])}else{serde_json::json!([{"path":"skill/SKILL.md","type":"blob","sha":"a".repeat(40),"size":80}])};
            let body=serde_json::json!({"sha":sha,"tree":tree,"truncated":false}).to_string();let response=format!("HTTP/1.1 {status} response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());socket.write_all(response.as_bytes()).await.unwrap();
        });}});
        let client=build_http_client().unwrap();assert!(fetch_full_tree(&client,&api,"qa/resume-tree",&"1".repeat(40)).await.is_err());failing.store(false,Ordering::SeqCst);
        let full=fetch_full_tree(&client,&api,"qa/resume-tree",&"1".repeat(40)).await.unwrap();assert!(!full.truncated);assert_eq!(full.tree.iter().filter(|i|i.path.ends_with("/SKILL.md")).count(),2);
        assert_eq!(paths.lock().unwrap().iter().filter(|p|p.ends_with(&"1".repeat(40))).count(),1);server.abort();
    }
}

#[cfg(test)]
mod discovery_state_regressions {
    use super::*;
    use crate::services::discovery_repair_tests::fixture;
    use std::sync::{Arc,atomic::{AtomicBool,AtomicUsize}};
    #[tokio::test]
    async fn evicted_tree_keeps_page_results_and_expired_session_cannot_resume(){
        let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();
        let(cfg,server)=fixture(1,100,Arc::new(AtomicBool::new(false)),Arc::new(AtomicUsize::new(0))).await;
        let result=marketplace_discover(&db,"repair immutable summary",1,Some(cfg.clone())).await.unwrap();
        discovery_cache().lock().unwrap().repos.retain(|r|r.origin!=cfg.api_base);
        let summary=&result.entries[0];let detail=marketplace_discovery_detail(&db,&summary.key,&summary.commit_sha,Some(cfg.clone())).await.unwrap();assert_eq!(detail.commit_sha,summary.commit_sha);assert!(detail.skill_md.contains("review fixture"));assert_eq!(detail.files,vec!["SKILL.md"]);
        {let mut c=discovery_cache().lock().unwrap();let p=c.pages.iter_mut().find(|p|p.session_id==result.session_id).unwrap();p.at=0;}
        let error=marketplace_discover_session(&db,"repair immutable summary",1,Some(&result.session_id),Some(cfg)).await.unwrap_err();assert_eq!(error.code,"DISCOVERY_EXPIRED");server.abort();
    }
    #[tokio::test]
    async fn page_single_flight_and_metadata_limit_keep_last_valid_checkpoint(){
        let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();
        let(cfg,server)=fixture(1,100,Arc::new(AtomicBool::new(false)),Arc::new(AtomicUsize::new(0))).await;
        let result=marketplace_discover(&db,"repair checkpoint",1,Some(cfg.clone())).await.unwrap();
        let page={discovery_cache().lock().unwrap().pages.iter().find(|p|p.session_id==result.session_id).unwrap().clone()};let key=page.key();
        discovery_cache().lock().unwrap().active.insert(key.clone());let lease=DiscoveryLease(key);
        let error=marketplace_discover(&db,"repair checkpoint",1,Some(cfg.clone())).await.unwrap_err();assert_eq!(error.code,"DISCOVERY_IN_PROGRESS");
        let mut huge=page.clone();huge.entries[0].description="x".repeat(6*1024*1024);assert!(save_discovery_page(&huge).is_err());
        {let c=discovery_cache().lock().unwrap();let kept=c.pages.iter().find(|p|p.session_id==result.session_id).unwrap();assert_eq!(kept.entries[0].description,page.entries[0].description);assert!(discovery_bytes(&c)<=DISCOVERY_BUDGET);}
        drop(lease);let again=marketplace_discover(&db,"repair checkpoint",1,Some(cfg)).await.unwrap();assert_eq!(again.checked,1);assert_eq!(again.entries.len(),1);server.abort();
    }
}
