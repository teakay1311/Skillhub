//! Local catalog snapshots. Library packages and sync manifests remain independent.
use crate::core::cas::sanitize_relative_path;
use crate::core::validation::{normalize_key, parse_and_validate_skill_md, scan_for_secrets};
use crate::core::{
    db::Database,
    error::{AppError, AppResult},
    models::MAX_PACKAGE_FILES,
};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

pub const CURATED_REPOS: [&str; 4] = [
    "anthropics/skills",
    "openai/plugins",
    "vercel-labs/agent-skills",
    "github/awesome-copilot",
];
pub const CACHE_LIMIT: usize = 100 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub path: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub license: String,
    pub requirements: String,
    pub risk: String,
    pub files: Vec<String>,
    pub skill_md: String,
    #[serde(default)]
    pub md_blob: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundledRepo {
    pub repo: String,
    pub commit_sha: String,
    pub tree_sha: String,
    pub entries: Vec<CatalogEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LicenseNotice {
    pub repo: String,
    pub commit_sha: String,
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundledCatalog {
    pub schema_version: u32,
    pub built_at: String,
    pub repos: Vec<BundledRepo>,
    pub notices: Vec<LicenseNotice>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct CatalogState {
    pub origin: String,
    pub snapshot_version: Option<String>,
    pub snapshot_built_at: Option<String>,
    pub last_checked_at: Option<String>,
    pub next_refresh_at: Option<String>,
    pub last_error_code: Option<String>,
    pub complete: bool,
    pub live_index_complete: bool,
    pub commit_etag: Option<String>,
    pub reference: Option<String>,
    pub md_blobs: BTreeMap<String, String>,
}

impl CatalogState {
    pub(crate) fn rate_limit_deadline(
        &self,
        now: chrono::DateTime<Utc>,
    ) -> Option<chrono::DateTime<Utc>> {
        (self.last_error_code.as_deref() == Some("RATE_LIMITED"))
            .then(|| self.next_refresh_at.as_deref().and_then(parse_date))
            .flatten()
            .filter(|deadline| *deadline > now)
    }

    fn reset_verification(&mut self, now: chrono::DateTime<Utc>) {
        if self.rate_limit_deadline(now).is_none() {
            self.last_error_code = None;
            self.next_refresh_at = None;
        }
        self.last_checked_at = None;
        self.commit_etag = None;
        self.reference = None;
        self.md_blobs.clear();
    }
}

fn parse_date(value: &str) -> Option<chrono::DateTime<Utc>> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

pub(crate) fn cache_freshness(
    meta: &CatalogState,
    content_date: &str,
    now: chrono::DateTime<Utc>,
) -> Option<chrono::DateTime<Utc>> {
    meta.last_checked_at
        .as_deref()
        .and_then(parse_date)
        .filter(|date| *date <= now)
        .or_else(|| parse_date(content_date).filter(|date| *date <= now))
}

/// Identifies the cached representation, excluding concurrent package downloads and retry metadata.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CacheRepresentation {
    pub commit: Option<String>,
    pub stored_count: i64,
    pub actual_count: i64,
    complete: bool,
    live_index_complete: bool,
    origin: String,
    snapshot_version: Option<String>,
    snapshot_built_at: Option<String>,
}

impl CacheRepresentation {
    pub(crate) fn is_complete(&self) -> bool {
        self.complete
            && self.commit.is_some()
            && self.stored_count == self.actual_count
            && (self.actual_count > 0 || self.origin == "live_empty")
    }
}

pub(crate) fn representation(
    conn: &Connection,
    id: &str,
    meta: &CatalogState,
) -> AppResult<CacheRepresentation> {
    let (commit, stored_count, actual_count) = conn.query_row(
        "SELECT indexed_commit,entry_count,(SELECT COUNT(*) FROM catalog_entries WHERE repo_id=?1) FROM catalog_repos WHERE repo_id=?1",
        [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(CacheRepresentation {
        commit,
        stored_count,
        actual_count,
        complete: meta.complete,
        live_index_complete:meta.live_index_complete,
        origin: meta.origin.clone(),
        snapshot_version: meta.snapshot_version.clone(),
        snapshot_built_at: meta.snapshot_built_at.clone(),
    })
}

fn reconcile_legacy_metadata(tx: &Transaction<'_>, now: chrono::DateTime<Utc>) -> AppResult<()> {
    const MARKER: &str = "catalog_cache_prune_fix_v1";
    let done: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM app_meta WHERE key=?1 AND value='1')",
        [MARKER],
        |r| r.get(0),
    )?;
    if done {
        return Ok(());
    }
    let mut stmt = tx.prepare("SELECT repo_id FROM catalog_repos")?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    for id in ids {
        let mut meta = state(tx, &id)?;
        let cache = representation(tx, &id, &meta)?;
        // Legacy ETags/blob IDs may describe the live cache that a fallback already replaced.
        meta.reset_verification(now);
        meta.complete = cache.is_complete();
        if cache.actual_count == 0 && cache.commit.is_none() {
            meta.origin = "pruned".into();
        }
        save_state(tx, &id, &meta)?;
        let label = if meta.rate_limit_deadline(now).is_some() {
            "Đạt giới hạn truy cập GitHub"
        } else {
            "Cần làm mới"
        };
        tx.execute(
            "UPDATE catalog_repos SET index_state=?1 WHERE repo_id=?2",
            params![label, id],
        )?;
    }
    tx.execute("INSERT INTO app_meta(key,value) VALUES(?1,'1') ON CONFLICT(key) DO UPDATE SET value=excluded.value", [MARKER])?;
    Ok(())
}

pub(crate) fn state(conn: &Connection, id: &str) -> AppResult<CatalogState> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key=?1",
            [format!("catalog_cache_v1:{id}")],
            |r| r.get(0),
        )
        .optional()?;
    // Old/malformed optional provenance never grants permission to overwrite a nonempty cache.
    Ok(raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub(crate) fn save_state(conn: &Connection, id: &str, state: &CatalogState) -> AppResult<()> {
    conn.execute("INSERT INTO app_meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![format!("catalog_cache_v1:{id}"),serde_json::to_string(state)?])?;
    Ok(())
}

pub fn entry_from_md(
    path: &str,
    md: &str,
    files: Vec<String>,
    license: &str,
    md_blob: Option<String>,
) -> AppResult<CatalogEntry> {
    let parsed = parse_and_validate_skill_md(md)?;
    if !scan_for_secrets("SKILL.md", md.as_bytes()).is_empty() {
        return Err(AppError::validation(
            "Nội dung nhạy cảm bị loại khỏi danh mục đóng gói.",
        ));
    }
    let (risk, _) = super::marketplace::evaluate_catalog_risk(md, &files);
    let category = super::marketplace::category_for(
        parsed.metadata.get("category").map(String::as_str),
        &format!("{path} {} {}", parsed.name, parsed.description),
        None,
    );
    let entry = CatalogEntry {
        path: path.into(),
        name: parsed.name,
        description: parsed.description,
        category,
        license: license.into(),
        requirements: parsed.compatibility.unwrap_or_default(),
        risk,
        files,
        skill_md: md.into(),
        md_blob,
    };
    validate_entry(&entry)?;
    Ok(entry)
}

fn valid_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn validate_entry(entry: &CatalogEntry) -> AppResult<()> {
    if !entry.path.is_empty() {
        sanitize_relative_path(&entry.path)?;
    }
    if entry.files.len() > MAX_PACKAGE_FILES
        || !entry.files.iter().any(|s| s == "SKILL.md")
        || entry.license.trim().is_empty()
    {
        return Err(AppError::validation(
            "Danh mục đóng gói thiếu dữ liệu hoặc vượt giới hạn.",
        ));
    }
    let mut seen = HashSet::new();
    for file in &entry.files {
        sanitize_relative_path(file)?;
        if !seen.insert(normalize_key(file)) {
            return Err(AppError::validation("Tệp trùng trong danh mục."));
        }
    }
    let parsed = parse_and_validate_skill_md(&entry.skill_md)?;
    let (risk, _) = super::marketplace::evaluate_catalog_risk(&entry.skill_md, &entry.files);
    if risk == "blocked"
        || !scan_for_secrets("SKILL.md", entry.skill_md.as_bytes()).is_empty()
        || risk != entry.risk
        || parsed.name != entry.name
        || parsed.description != entry.description
        || entry.md_blob.as_deref().is_some_and(|s| !valid_sha(s))
    {
        return Err(AppError::validation(
            "Danh mục đóng gói không vượt qua xác minh.",
        ));
    }
    Ok(())
}

impl BundledCatalog {
    pub fn validate(&self) -> AppResult<()> {
        if self.schema_version != 1
            || chrono::DateTime::parse_from_rfc3339(&self.built_at).is_err()
            || self.repos.len() != CURATED_REPOS.len()
        {
            return Err(AppError::validation(
                "Định dạng danh mục đóng gói không hợp lệ.",
            ));
        }
        for notice in &self.notices {
            if !scan_for_secrets("NOTICE", notice.text.as_bytes()).is_empty() {
                return Err(AppError::validation(
                    "Ghi nhận nguồn chứa nội dung nhạy cảm.",
                ));
            }
        }
        let mut repos = HashSet::new();
        for repo in &self.repos {
            if !CURATED_REPOS.contains(&repo.repo.as_str())
                || !repos.insert(repo.repo.clone())
                || !valid_sha(&repo.commit_sha)
                || !valid_sha(&repo.tree_sha)
                || repo.entries.is_empty()
            {
                return Err(AppError::validation(
                    "Nguồn danh mục đóng gói chưa được xác minh.",
                ));
            }
            let mut paths = HashSet::new();
            for entry in &repo.entries {
                validate_entry(entry)?;
                if !paths.insert(&entry.path) {
                    return Err(AppError::validation("Skill trùng trong danh mục."));
                }
            }
            if !self.notices.iter().any(|n| {
                n.repo == repo.repo && n.commit_sha == repo.commit_sha && !n.text.trim().is_empty()
            }) {
                return Err(AppError::validation(
                    "Thiếu ghi nhận giấy phép của nguồn đóng gói.",
                ));
            }
        }
        Ok(())
    }
}

pub fn bundled() -> AppResult<&'static BundledCatalog> {
    static CATALOG: OnceLock<Result<BundledCatalog, String>> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            let bytes = include_bytes!("../../resources/marketplace-snapshot.json");
            if bytes.len() > CACHE_LIMIT {
                return Err("Danh mục đóng gói vượt ngân sách 100 MiB.".into());
            }
            let expected = include_str!("../../resources/marketplace-snapshot.sha256").trim();
            if hex::encode(Sha256::digest(bytes)) != expected {
                return Err("Checksum danh mục đóng gói không khớp.".into());
            }
            let catalog: BundledCatalog = serde_json::from_slice(bytes)
                .map_err(|_| "Không đọc được danh mục đóng gói.".to_string())?;
            catalog.validate().map_err(|e| e.message)?;
            Ok(catalog)
        })
        .as_ref()
        .map_err(|s| AppError::validation(s.clone()))
}

pub(crate) fn snapshot_version() -> &'static str {
    include_str!("../../resources/marketplace-snapshot.sha256").trim()
}

/// Publish one complete source without changing library records or source configuration.
pub(crate) fn write_entries(
    tx: &Connection,
    id: &str,
    repo: &str,
    commit: &str,
    date: &str,
    entries: &[CatalogEntry],
) -> AppResult<()> {
    let mut stmt=tx.prepare("SELECT skill_dir,entry_id,canonical_repo,commit_sha,package_hash FROM catalog_entries WHERE repo_id=?1")?;
    let old: HashMap<String, (String, String, String, Option<String>)> = stmt
        .query_map([id], |r| {
            Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        })?
        .collect::<Result<_, _>>()?;
    drop(stmt);
    let wanted: HashSet<_> = entries.iter().map(|e| e.path.as_str()).collect();
    for (path, (entry_id, _, _, _)) in &old {
        if !wanted.contains(path.as_str()) {
            tx.execute("DELETE FROM catalog_entries WHERE entry_id=?1", [entry_id])?;
        }
    }
    for e in entries {
        let previous = old.get(&e.path);
        let entry_id = previous
            .map(|p| p.0.clone())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let hash = previous
            .filter(|p| p.1.eq_ignore_ascii_case(repo) && p.2 == commit)
            .and_then(|p| p.3.as_deref());
        tx.execute("INSERT INTO catalog_entries(entry_id,repo_id,canonical_repo,skill_dir,display_name,description,category,commit_sha,updated_at,license,requirements,risk,files_json,skill_md_cache,package_hash)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
            ON CONFLICT(entry_id) DO UPDATE SET canonical_repo=excluded.canonical_repo,display_name=excluded.display_name,description=excluded.description,category=excluded.category,commit_sha=excluded.commit_sha,updated_at=excluded.updated_at,license=excluded.license,requirements=excluded.requirements,risk=excluded.risk,files_json=excluded.files_json,skill_md_cache=excluded.skill_md_cache,package_hash=excluded.package_hash",
            params![entry_id,id,repo,e.path,e.name,e.description,e.category,commit,date,e.license,e.requirements,e.risk,serde_json::to_string(&e.files)?,e.skill_md,hash])?;
    }
    Ok(())
}

fn publish_bundle(
    tx: &Connection,
    id: &str,
    canonical: &str,
    source: &BundledRepo,
    catalog: &BundledCatalog,
) -> AppResult<()> {
    write_entries(
        tx,
        id,
        canonical,
        &source.commit_sha,
        &catalog.built_at,
        &source.entries,
    )?;
    tx.execute("UPDATE catalog_repos SET etag=NULL,indexed_commit=?1,entry_count=?2,index_state='Danh mục đi kèm ứng dụng',updated_at=?3 WHERE repo_id=?4",
        params![source.commit_sha,source.entries.len(),catalog.built_at,id])?;
    let mut meta = state(tx, id)?;
    meta.origin = "bundled".into();
    meta.snapshot_version = Some(snapshot_version().into());
    meta.snapshot_built_at = Some(catalog.built_at.clone());
    meta.complete = true;
    meta.live_index_complete = false;
    // A HEAD ETag for a newer live cache cannot validate this older bundled representation.
    meta.reset_verification(Utc::now());
    meta.md_blobs = source
        .entries
        .iter()
        .filter_map(|e| e.md_blob.as_ref().map(|b| (e.path.clone(), b.clone())))
        .collect();
    save_state(tx, id, &meta)
}

pub fn seed_bundled_catalog(db: &Database) -> AppResult<()> {
    seed_catalog(db, bundled()?)
}

pub(crate) fn seed_catalog(db: &Database, catalog: &BundledCatalog) -> AppResult<()> {
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;
    reconcile_legacy_metadata(&tx, Utc::now())?;
    for source in &catalog.repos {
        let current:Option<(String,String)>=tx.query_row("SELECT repo_id,canonical_repo FROM catalog_repos WHERE canonical_repo=?1 COLLATE NOCASE AND enabled=1 AND deleted_at IS NULL AND indexed_commit IS NULL AND entry_count=0 AND NOT EXISTS(SELECT 1 FROM catalog_entries ce WHERE ce.repo_id=catalog_repos.repo_id)",[&source.repo],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
        if let Some((id, canonical)) = current {
            publish_bundle(&tx, &id, &canonical, source, catalog)?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub const SEED_WARNING:&str="Đã lưu cấu hình, chưa nạp được danh mục.";

/// Called by source mutations under their transaction. Cache failure never undoes restored data.
pub(crate) fn ensure_default_repo(conn:&Connection,id:&str){
    let eligible=conn.query_row("SELECT canonical_repo FROM catalog_repos WHERE repo_id=?1 AND enabled=1 AND deleted_at IS NULL AND indexed_commit IS NULL AND entry_count=0 AND NOT EXISTS(SELECT 1 FROM catalog_entries WHERE repo_id=?1)",[id],|r|r.get::<_,String>(0)).optional();
    let Ok(Some(repo))=eligible else{return};
    if !CURATED_REPOS.iter().any(|r|r.eq_ignore_ascii_case(&repo)){return;}
    let result=(||->AppResult<()>{
        conn.execute_batch("SAVEPOINT catalog_default_seed")?;
        let catalog=bundled()?;
        let source=catalog.repos.iter().find(|r|r.repo.eq_ignore_ascii_case(&repo)).ok_or_else(||AppError::validation("Snapshot thiếu nguồn mặc định."))?;
        publish_bundle(conn,id,&repo,source,catalog)?;
        conn.execute_batch("RELEASE catalog_default_seed")?;Ok(())
    })();
    if let Err(error)=result{
        let _=conn.execute_batch("ROLLBACK TO catalog_default_seed; RELEASE catalog_default_seed");
        let _=conn.execute("UPDATE catalog_repos SET index_state=?2 WHERE repo_id=?1",params![id,SEED_WARNING]);
        let _=conn.execute("INSERT INTO logs(timestamp,op_type,title,message) VALUES(?1,'catalog_seed',?2,?3)",params![Utc::now().to_rfc3339(),SEED_WARNING,format!("{repo}: {}",error.title)]);
    }
}

pub(crate) fn seed_warnings(conn:&Connection)->AppResult<Vec<String>>{
    let mut stmt=conn.prepare("SELECT canonical_repo FROM catalog_repos WHERE enabled=1 AND deleted_at IS NULL AND index_state=?1")?;
    let rows=stmt.query_map([SEED_WARNING],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
    Ok(rows.into_iter().map(|repo|format!("{repo}: {SEED_WARNING}")).collect())
}

/// Evict entire expired sources, retaining a bounded bundled floor for enabled defaults.
pub fn prune(db: &Database) -> AppResult<usize> {
    let catalog = bundled()?;
    prune_with(db, catalog, CACHE_LIMIT as i64)
}

pub(crate) fn prune_with(db: &Database, catalog: &BundledCatalog, limit: i64) -> AppResult<usize> {
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;
    let total:i64=tx.query_row("SELECT COALESCE(SUM(LENGTH(CAST(COALESCE(skill_md_cache,'') AS BLOB))),0) FROM catalog_entries",[],|r|r.get(0))?;
    if total <= limit {
        return Ok(0);
    }
    let now = Utc::now();
    let cutoff = now - chrono::Duration::hours(24);
    let mut stmt=tx.prepare("SELECT cr.repo_id,cr.canonical_repo,cr.enabled,cr.deleted_at,COUNT(ce.entry_id),MAX(ce.updated_at) FROM catalog_repos cr JOIN catalog_entries ce ON ce.repo_id=cr.repo_id GROUP BY cr.repo_id ORDER BY MAX(ce.updated_at)")?;
    let victims: Vec<(String, String, bool, Option<String>, usize, String)> = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    drop(stmt);
    let mut removed = 0;
    for (id, repo, enabled, deleted, count, content_date) in victims {
        let meta = state(&tx, &id)?;
        if meta.origin == "bundled"
            || !cache_freshness(&meta, &content_date, now).is_some_and(|date| date < cutoff)
        {
            continue;
        }
        if let Some(source) = catalog
            .repos
            .iter()
            .find(|s| s.repo.eq_ignore_ascii_case(&repo))
            .filter(|_| enabled && deleted.is_none())
        {
            publish_bundle(&tx, &id, &repo, source, catalog)?;
        } else {
            tx.execute("DELETE FROM catalog_entries WHERE repo_id=?1", [&id])?;
            tx.execute("UPDATE catalog_repos SET etag=NULL,indexed_commit=NULL,entry_count=0,index_state='Cần làm mới' WHERE repo_id=?1",[&id])?;
            let mut meta = meta;
            meta.complete = false;
            meta.live_index_complete = false;
            meta.origin = "pruned".into();
            meta.snapshot_version = None;
            meta.snapshot_built_at = None;
            meta.reset_verification(now);
            save_state(&tx, &id, &meta)?;
        }
        removed += count;
    }
    tx.commit()?;
    Ok(removed)
}
