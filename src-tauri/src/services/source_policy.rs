//! Local installation grants outlive scan snapshots; source protection never grants ownership.
use super::agents::{authorized_roots, AgentRootSpec};
use crate::core::{
    error::{AppError, AppResult},
    fs_atomic::{physical_key_for, readable_skill_source},
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const PREFIX: &str = "installation_policy_v1:";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct RootIdentity {
    pub agent_uuid: String,
    pub root_uuid: Option<String>,
    pub root_path: PathBuf,
    pub scope: String,
    pub project_uuid: Option<String>,
}

impl From<&AgentRootSpec> for RootIdentity {
    fn from(root: &AgentRootSpec) -> Self {
        Self {
            agent_uuid: root.agent_uuid.clone(),
            root_uuid: root.root_uuid.clone(),
            root_path: root.path.clone(),
            scope: root.scope.clone(),
            project_uuid: root.project_uuid.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SourceBinding {
    pub candidate_id: String,
    pub physical_key: String,
    pub agent_uuid: String,
    pub root_uuid: Option<String>,
    pub root_path: PathBuf,
    pub scope: String,
    pub project_uuid: Option<String>,
    pub read_only: bool,
    #[serde(default)]
    pub entry_path: Option<PathBuf>,
    #[serde(default)]
    pub target_path: Option<PathBuf>,
    #[serde(default)]
    pub is_symlink: bool,
}

impl SourceBinding {
    pub(crate) fn root(&self) -> RootIdentity {
        RootIdentity {
            agent_uuid: self.agent_uuid.clone(),
            root_uuid: self.root_uuid.clone(),
            root_path: self.root_path.clone(),
            scope: self.scope.clone(),
            project_uuid: self.project_uuid.clone(),
        }
    }

    pub(crate) fn matches(&self, root: &AgentRootSpec) -> bool {
        self.root() == RootIdentity::from(root) && self.read_only == root.read_only
    }

    pub(crate) fn live(&self) -> bool {
        let Some(entry) = &self.entry_path else {
            return false;
        };
        if entry.parent() != Some(self.root_path.as_path()) {
            return false;
        }
        if self.is_symlink {
            fs::symlink_metadata(entry).is_ok_and(|m| m.file_type().is_symlink())
                && fs::canonicalize(entry).ok() == self.target_path
                && (self.target_path.is_none()
                    || self.physical_key.starts_with("entry:")
                    || self
                        .target_path
                        .as_ref()
                        .is_some_and(|p| physical_key_for(p) == self.physical_key))
        } else {
            readable_skill_source(&self.root_path, entry, &self.physical_key)
        }
    }

    fn protects(&self, target: &Path) -> bool {
        if !self.is_symlink && !self.read_only {
            return false;
        }
        let Some(entry) = &self.entry_path else {
            return true;
        };
        if !entry.is_absolute() || entry.parent() != Some(self.root_path.as_path()) {
            return true;
        }
        let meta = match fs::symlink_metadata(entry) {
            Ok(m) => m,
            Err(e) => return e.kind() != std::io::ErrorKind::NotFound,
        };
        if self.is_symlink && !meta.file_type().is_symlink() {
            return false;
        }
        match fs::canonicalize(entry) {
            Ok(path) => path == target,
            // A dangling/inaccessible link is unresolved, not proof of removal.
            Err(_) => true,
        }
    }
}

#[cfg(test)]
pub(crate) mod history_metrics {
    use rusqlite::Connection;
    use std::{collections::HashMap,sync::{Mutex,OnceLock}};
    #[derive(Clone,Copy,Default,Debug,serde::Serialize)]
    pub struct Counts {pub calls:usize,pub missing:usize,pub walks:usize,pub rows:usize}
    static COUNTS:OnceLock<Mutex<HashMap<String,Counts>>>=OnceLock::new();
    pub struct Guard(String);
    pub fn start(conn:&Connection)->Guard {
        let key=conn.path().unwrap().to_owned();assert!(COUNTS.get_or_init(Default::default).lock().unwrap().insert(key.clone(),Counts::default()).is_none());Guard(key)
    }
    impl Guard {
        pub fn counts(&self)->Counts {*COUNTS.get_or_init(Default::default).lock().unwrap().get(&self.0).unwrap()}
        pub fn reset(&self) {*COUNTS.get_or_init(Default::default).lock().unwrap().get_mut(&self.0).unwrap()=Counts::default();}
    }
    impl Drop for Guard {fn drop(&mut self){COUNTS.get_or_init(Default::default).lock().unwrap().remove(&self.0);}}
    pub(super) fn add(conn:&Connection,event:&str,n:usize) {
        let Some(key)=conn.path() else{return};let mut map=COUNTS.get_or_init(Default::default).lock().unwrap();let Some(c)=map.get_mut(key) else{return};
        match event {"calls"=>c.calls+=n,"missing"=>c.missing+=n,"walks"=>c.walks+=n,"rows"=>c.rows+=n,_=>unreachable!()}
    }
}

/// Namespace evidence for one decision phase. Classification never resolves the DB.
/// Stored read-only/alias protection and grants remain separate from this index.
pub(crate) struct ContextIndex {
    roots: std::collections::BTreeMap<RootIdentity, bool>,
    paths: std::collections::BTreeMap<PathBuf, bool>,
}
impl ContextIndex {
    pub(crate) fn from_roots(roots:&[AgentRootSpec])->Self {
        let mut index=Self{roots:Default::default(),paths:Default::default()};
        for root in roots {index.insert(RootIdentity::from(root),root.read_only);}
        index
    }
    fn insert(&mut self,root:RootIdentity,protected:bool) {
        self.paths.entry(root.root_path.clone()).and_modify(|p|*p|=protected).or_insert(protected);
        self.roots.insert(root,protected);
    }
    pub(crate) fn root_protected(&self,root:&RootIdentity)->bool {
        self.paths.get(&root.root_path).copied().unwrap_or(false)
            || self.roots.get(root).copied().unwrap_or_else(||super::agents::source_root_namespace(&root.root_path,false).0)
    }
    pub(crate) fn namespace_protected<'a>(&self,path:&Path,sources:impl IntoIterator<Item=&'a SourceBinding>)->bool {
        let declared=path.parent().and_then(|p|self.paths.get(p)).copied();
        if declared==Some(true){return true;}
        let mut personal=declared==Some(false);
        for source in sources {
            if !source.is_symlink && source.entry_path.as_deref()==Some(path) {
                if source.entry_path.as_deref().and_then(Path::parent)!=Some(source.root_path.as_path()) || self.root_protected(&source.root()) {return true;}
                personal=true;
            }
        }
        !personal && super::agents::source_namespace(path,false).0
    }
    /// History is consulted only for missing contexts, outside the pure classifier.
    /// No adapter/parent marker exists in v1 bindings: ambiguous history stays blocked.
    pub(crate) fn with_history(conn:&Connection,roots:&[AgentRootSpec],sources:&[SourceBinding])->AppResult<Self> {
        #[cfg(test)] history_metrics::add(conn,"calls",1);
        let mut index=Self::from_roots(roots);
        let mut missing=sources.iter().map(SourceBinding::root).filter(|r|!index.roots.contains_key(r) && super::agents::source_root_namespace(&r.root_path,false).0)
            .collect::<std::collections::BTreeSet<_>>();
        #[cfg(test)] history_metrics::add(conn,"missing",missing.len());
        if missing.is_empty(){return Ok(index);}
        #[cfg(test)] history_metrics::add(conn,"walks",1);
        let mut q=conn.prepare("SELECT agent_uuid FROM agents WHERE adapter_key='hermes' AND json_valid(capabilities_json) AND json_extract(capabilities_json,'$.layout')='categorized'")?;
        let hermes=q.query_map([],|r|r.get::<_,String>(0))?.collect::<Result<std::collections::HashSet<_>,_>>()?;
        let mut q=conn.prepare("SELECT run_uuid,counts_json,scope_json FROM scan_runs WHERE status='completed' ORDER BY started_at DESC,rowid DESC")?;
        for row in q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))? {
            let (id,counts,raw)=row?;
            #[cfg(test)] history_metrics::add(conn,"rows",1);
            if super::scanner::validated_scan_cache_version(&id,&counts,&raw)!=Some(2){continue;}
            let scope:serde_json::Value=serde_json::from_str(&raw)?;
            let Ok(success)=serde_json::from_value::<Vec<RootIdentity>>(scope["successful_roots"].clone()) else{continue};
            let Ok(recorded)=serde_json::from_value::<Vec<RootIdentity>>(scope["source_roots"].clone()) else{continue};
            let Ok(bindings)=serde_json::from_value::<Vec<SourceBinding>>(scope["source_bindings"].clone()) else{continue};
            for root in success.iter().filter(|r|missing.contains(*r)).cloned().collect::<Vec<_>>() {
                // Only the most recent successful evidence for this identity can establish provenance.
                missing.remove(&root);
                if !hermes.contains(&root.agent_uuid) || !root.root_path.is_absolute(){continue;}
                let mut parents=recorded.iter().filter(|p|p.agent_uuid==root.agent_uuid && p.root_uuid==root.root_uuid
                    && p.scope==root.scope && p.project_uuid==root.project_uuid && root.root_path!=p.root_path
                    && root.root_path.starts_with(&p.root_path) && success.contains(p)).collect::<Vec<_>>();
                parents.sort_by_key(|p|p.root_path.components().count());
                let Some(parent)=parents.first() else{continue};
                if parents.iter().any(|p|!p.root_path.starts_with(&parent.root_path)) || super::agents::source_root_namespace(&parent.root_path,false).0 {continue;}
                let independent=roots.iter().any(|r|r.agent_uuid==root.agent_uuid && r.path==root.root_path)
                    || conn.query_row("SELECT EXISTS(SELECT 1 FROM scan_roots WHERE canonical_path=?1 AND enabled=1)",[root.root_path.to_string_lossy()],|r|r.get::<_,bool>(0))?;
                if independent {continue;}
                let evidence=bindings.iter().filter(|b|b.root()==root).collect::<Vec<_>>();
                if evidence.is_empty() || evidence.iter().any(|b|b.read_only || b.is_symlink || !b.live()) {continue;}
                if sources.iter().filter(|b|b.root()==root).any(|b|!evidence.iter().any(|e|e.physical_key==b.physical_key && e.entry_path==b.entry_path && e.target_path==b.target_path)){continue;}
                index.insert(root,false);
            }
            if missing.is_empty(){break;}
        }
        Ok(index)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct InstallationPolicy {
    version: u8,
    base_ownership: Option<String>,
    sources: Vec<SourceBinding>,
    #[serde(default)]
    unverified_roots: Vec<RootIdentity>,
}

fn load(conn: &Connection, key: &str, ownership: &str) -> AppResult<InstallationPolicy> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key=?1",
            [format!("{PREFIX}{key}")],
            |r| r.get(0),
        )
        .optional()?;
    load_raw(conn,key,ownership,raw)
}
fn load_raw(conn:&Connection,key:&str,ownership:&str,raw:Option<String>)->AppResult<InstallationPolicy> {
    if let Some(raw) = raw {
        if let Ok(mut p) = serde_json::from_str::<InstallationPolicy>(&raw) {
            if p.version == 1
                && p.base_ownership
                    .as_deref()
                    .is_none_or(|r| matches!(r, "managed" | "adopted" | "unmanaged"))
                && p.sources.iter().all(|s| {
                    s.physical_key == key
                        && s.root_path.is_absolute()
                        && s.entry_path.as_ref().is_some_and(|e| {
                            e.is_absolute() && e.parent() == Some(s.root_path.as_path())
                        })
                })
                && p.unverified_roots
                    .iter()
                    .all(|r| r.root_path.is_absolute() && !r.agent_uuid.is_empty())
            {
                // A concrete stored grant is provenance too (e.g. an older app's update).
                if matches!(ownership, "managed" | "adopted") {
                    p.base_ownership = Some(ownership.into());
                }
                return Ok(p);
            }
        }
        // Malformed or future metadata blocks only this installation; never overwrite evidence.
        return Ok(InstallationPolicy {
            version: 0,
            base_ownership: None,
            sources: vec![],
            unverified_roots: vec![],
        });
    }
    let mut sources = Vec::<SourceBinding>::new();
    let mut unverified_roots = Vec::new();
    let mut stmt = conn.prepare("SELECT source_json FROM observations WHERE physical_key=?1 AND source_json IS NOT NULL ORDER BY observed_at DESC,rowid DESC")?;
    for raw in stmt.query_map([key], |r| r.get::<_, String>(0))? {
        if let Ok(bindings) = serde_json::from_str::<Vec<SourceBinding>>(&raw?) {
            for b in bindings {
                if b.physical_key == key
                    && b.root_path.is_absolute()
                    && !b.agent_uuid.is_empty()
                    && b.entry_path.as_ref().is_none_or(|entry| {
                        !entry.is_absolute() || entry.parent() != Some(b.root_path.as_path())
                    })
                {
                    // v1 history had no entry paths. Keep its root context for metadata-only
                    // verification, rather than writing a malformed v2 source record.
                    unverified_roots.push(b.root());
                    continue;
                }
                if b.physical_key == key
                    && !sources
                        .iter()
                        .any(|s| s.root() == b.root() && s.entry_path == b.entry_path)
                {
                    sources.push(b);
                }
            }
        }
    }
    if ownership == "protected" {
        unverified_roots.extend(consumer_roots(conn, key)?.iter().map(RootIdentity::from));
    }
    unverified_roots.sort();
    unverified_roots.dedup();
    Ok(InstallationPolicy {
        version: 1,
        base_ownership: matches!(ownership, "managed" | "adopted" | "unmanaged")
            .then(|| ownership.into()),
        sources,
        unverified_roots,
    })
}

fn save(conn: &Connection, key: &str, policy: &InstallationPolicy) -> AppResult<()> {
    conn.execute("INSERT INTO app_meta(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![format!("{PREFIX}{key}"), serde_json::to_string(policy)?])?;
    Ok(())
}

fn role(policy: &InstallationPolicy, path: &Path,context:&ContextIndex) -> String {
    if policy.version != 1
        || super::agents::live_path_guard(path).0
        || context.namespace_protected(path,&policy.sources)
        || policy.sources.iter().any(|s| s.protects(path))
        || policy
            .unverified_roots
            .iter()
            .any(|r| root_aliases_target(&r.root_path, path))
    {
        "protected".into()
    } else {
        policy
            .base_ownership
            .clone()
            .unwrap_or_else(|| "unmanaged".into())
    }
}

pub(crate) fn reconcile(
    conn: &Connection,
    key: &str,
    path: &Path,
    previous: &str,
    sources: &[SourceBinding],
    completed_roots: &[RootIdentity],
    context:&ContextIndex,
) -> AppResult<String> {
    let mut policy = load(conn, key, previous)?;
    if policy.version != 1 {
        return Ok("protected".into());
    }
    policy
        .sources
        .retain(|s| !completed_roots.contains(&s.root()));
    policy
        .unverified_roots
        .retain(|r| !completed_roots.contains(r));
    for source in sources {
        policy
            .sources
            .retain(|s| s.root() != source.root() || s.entry_path != source.entry_path);
        let mut source = source.clone();
        source.physical_key = key.into();
        policy.sources.push(source);
    }
    let ownership = role(&policy, path,context);
    save(conn, key, &policy)?;
    Ok(ownership)
}

pub(crate) fn grant(conn: &Connection, key: &str, ownership: &str) -> AppResult<()> {
    if !matches!(ownership, "managed" | "adopted") {
        return Ok(());
    }
    let mut policy = load(conn, key, ownership)?;
    if policy.version != 1 {
        return Err(AppError::validation(
            "Không xác minh được quyền bản cài. Vui lòng quét lại.",
        ));
    }
    policy.base_ownership = Some(ownership.into());
    save(conn, key, &policy)
}

pub(crate) fn migrate(conn: &Connection, old: &str, new: &str) -> AppResult<()> {
    if old == new {
        return Ok(());
    }
    super::source_registry::migrate_target_hint(conn,old,new)?;
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key=?1",
            [format!("{PREFIX}{old}")],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(raw) = raw {
        // A destination policy is evidence too; never silently replace it.
        if conn
            .prepare("SELECT 1 FROM app_meta WHERE key=?1")?
            .exists([format!("{PREFIX}{new}")])?
        {
            return Err(AppError::validation(
                "Metadata bản cài đích đã thay đổi. Vui lòng quét lại.",
            ));
        }
        if let Ok(mut p) = serde_json::from_str::<InstallationPolicy>(&raw) {
            if p.version == 1 {
                for s in &mut p.sources {
                    s.physical_key = new.into();
                }
                save(conn, new, &p)?;
            } else {
                conn.execute(
                    "INSERT INTO app_meta(key,value) VALUES (?1,?2)",
                    params![format!("{PREFIX}{new}"), raw],
                )?;
            }
        } else {
            conn.execute(
                "INSERT INTO app_meta(key,value) VALUES (?1,?2)",
                params![format!("{PREFIX}{new}"), raw],
            )?;
        }
        forget(conn, old)?;
    }
    Ok(())
}

pub(crate) fn forget(conn: &Connection, key: &str) -> AppResult<()> {
    let policy=load(conn,key,"unmanaged")?;
    super::source_registry::preserve_policy(conn,&policy.sources,&policy.unverified_roots)?;
    conn.execute(
        "DELETE FROM app_meta WHERE key=?1",
        [format!("{PREFIX}{key}")],
    )?;
    Ok(())
}

pub(crate) fn refresh_removed_sources(
    conn: &Connection,
    completed: &[RootIdentity],
    current: &[SourceBinding],
    context:&ContextIndex,
) -> AppResult<()> {
    let mut stmt = conn.prepare("SELECT physical_key,canonical_path,ownership FROM physical_installations WHERE presence!='uninstalled'")?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (key, path, ownership) in rows {
        let mut p = load(conn, &key, &ownership)?;
        if p.version != 1 {
            continue;
        }
        let before = (p.sources.len(), p.unverified_roots.len());
        p.sources.retain(|s| {
            !completed.contains(&s.root())
                || current.iter().any(|c| {
                    c.physical_key == key && c.root() == s.root() && c.entry_path == s.entry_path
                })
        });
        p.unverified_roots.retain(|r| !completed.contains(r));
        if (p.sources.len(), p.unverified_roots.len()) != before {
            conn.execute(
                "UPDATE physical_installations SET ownership=?1 WHERE physical_key=?2",
                params![role(&p, Path::new(&path),context), key],
            )?;
            save(conn, &key, &p)?;
        }
    }
    Ok(())
}

/// Preflight examines metadata only, including aliases in roots belonging to other consumers.
pub(crate) fn mutation_protected(
    conn: &Connection,
    key: &str,
    path: &Path,
    ownership: &str,
) -> AppResult<bool> {
    Ok(protection_reason(conn,key,path,ownership)?.is_some())
}

pub(crate) fn protection_reason(conn: &Connection,key: &str,path: &Path,ownership: &str) -> AppResult<Option<String>> {
    if path.canonicalize().is_err() && path.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Ok(Some("Đường dẫn chứa .. chưa xác minh được. Hãy chọn lại nguồn.".into()));
    }
    let roots=authorized_roots(conn,None,true)?;
    let context=super::source_registry::context_index(conn,&roots)?;
    // Old classifications cannot loosen a grant until this root is verified again.
    let requirements=super::scan_cache::current(conn)?;
    if consumer_roots(conn,key)?.iter().any(|r|super::scan_cache::root_pending(&requirements,r)) {
        return Ok(Some("Quyền nguồn đã thay đổi. Cần quét lại root trước khi chỉnh sửa.".into()));
    }
    if let Some(reason)=super::source_registry::protection_reason_with_context(conn,path,&context)? {return Ok(Some(reason));}
    if role(&load(conn, key, ownership)?, path,&context) == "protected" {
        return Ok(Some("Bản cài có nguồn chỉ đọc/liên kết hoặc metadata quyền chưa xác minh. Hãy kiểm tra nguồn và quét lại.".into()));
    }
    for root in consumer_roots(conn, key)? {
        if root.read_only && path.parent() == Some(root.path.as_path()) {
            return Ok(Some(format!("Bản cài thuộc root chỉ đọc '{}'.",root.path.display())));
        }
        if root_aliases_target(&root.path, path) {
            return Ok(Some(format!("Root '{}' có liên kết hoặc chưa đủ quyền xác minh. Hãy kiểm tra nguồn và quét lại.",root.path.display())));
        }
    }
    Ok(None)
}

fn consumer_roots(conn: &Connection, key: &str) -> AppResult<Vec<AgentRootSpec>> {
    let mut stmt = conn.prepare(
        "SELECT agent_uuid,scope,project_uuid FROM agent_consumers WHERE physical_key=?1",
    )?;
    let consumers = stmt
        .query_map([key], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(authorized_roots(conn, None, true)?
        .into_iter()
        .filter(|root| {
            consumers
                .iter()
                .any(|c| c.0 == root.agent_uuid && c.1 == root.scope && c.2 == root.project_uuid)
        })
        .collect())
}

fn root_aliases_target(root: &Path, path: &Path) -> bool {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return false,
        Err(_) => return true,
    };
    for entry in entries {
        let Ok(entry) = entry else {
            return true;
        };
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            return true;
        };
        if meta.file_type().is_symlink() {
            match fs::canonicalize(entry.path()) {
                Ok(target) if target == path => return true,
                Ok(_) => (),
                Err(_) => {
                    // Known unresolved sources were checked above. An unrelated dangling
                    // alias must not disable every other installation in this root.
                    if let Ok(link) = fs::read_link(entry.path()) {
                        let absolute = if link.is_absolute() {
                            link
                        } else {
                            root.join(link)
                        };
                        if crate::core::fs_atomic::canonicalize_best_effort(&absolute) == path {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

pub(crate) fn preserve_context(conn: &Connection, key: &str) -> AppResult<()> {
    super::source_registry::ensure(conn)?;
    let ownership: Option<String> = conn
        .query_row(
            "SELECT ownership FROM physical_installations WHERE physical_key=?1",
            [key],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(ownership) = ownership {
        let policy = load(conn, key, &ownership)?;
        if policy.version == 1 {
            save(conn, key, &policy)?;
        }
    }
    Ok(())
}

/// Only source metadata is exported here; grants remain private to each installation.
pub(crate) fn known_contexts(conn: &Connection) -> AppResult<(Vec<SourceBinding>, Vec<(RootIdentity, PathBuf)>)> {
    Ok(context_evidence(conn,false)?.0)
}
#[derive(Default)]
pub(crate) struct SourceProtection {
    pub paths:std::collections::BTreeSet<PathBuf>,
    pub entries:std::collections::BTreeMap<PathBuf,(SourceBinding,PathBuf)>,
}
/// Reuse the same policy read; projection also needs real blockers, not every empty policy.
pub(crate) fn context_evidence(conn:&Connection,collect_protection:bool)->AppResult<((Vec<SourceBinding>,Vec<(RootIdentity,PathBuf)>),SourceProtection)> {
    let mut protected=SourceProtection::default();
    // Read each policy once with its installation instead of preparing one query per target.
    let mut stmt=conn.prepare("SELECT p.physical_key,p.canonical_path,p.ownership,m.value FROM physical_installations p
        LEFT JOIN app_meta m ON m.key='installation_policy_v1:'||p.physical_key WHERE p.presence!='uninstalled'")?;
    let rows=stmt.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?)))?.collect::<Result<Vec<_>,_>>()?;
    let mut sources = Vec::new(); let mut unresolved = Vec::new();
    for (key,path,ownership,raw) in rows {
        let policy = load_raw(conn,&key,&ownership,raw)?;
        if collect_protection {
            if policy.version!=1 {protected.paths.insert(PathBuf::from(&path));}
            else if let Some(source)=policy.sources.iter().find(|s|s.protects(Path::new(&path))) {
                protected.paths.insert(PathBuf::from(&path));
                if let Some(entry)=&source.entry_path {protected.entries.insert(entry.clone(),(source.clone(),PathBuf::from(&path)));}
            } else if policy.unverified_roots.iter().any(|r|root_aliases_target(&r.root_path,Path::new(&path))) {protected.paths.insert(PathBuf::from(&path));}
        }
        let unknown = policy.version != 1 || policy.sources.is_empty();
        sources.extend(policy.sources);
        for root in policy.unverified_roots { unresolved.push((root, PathBuf::from(&path))); }
        if unknown {
            for root in consumer_roots(conn, &key)? { unresolved.push((RootIdentity::from(&root), PathBuf::from(&path))); }
            let mut history = conn.prepare("SELECT source_json FROM observations WHERE physical_key=?1 AND source_json IS NOT NULL ORDER BY observed_at DESC,rowid DESC")?;
            for raw in history.query_map([&key], |r| r.get::<_,String>(0))? {
                if let Ok(bindings) = serde_json::from_str::<Vec<SourceBinding>>(&raw?) { sources.extend(bindings); }
            }
        }
    }
    Ok(((sources,unresolved),protected))
}

pub(crate) fn preserve_agent_scope(conn: &Connection, agent: &str, scope: &str) -> AppResult<()> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT physical_key FROM agent_consumers WHERE agent_uuid=?1 AND scope=?2",
    )?;
    let keys = stmt
        .query_map(params![agent, scope], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for key in keys {
        preserve_context(conn, &key)?;
    }
    Ok(())
}

pub(crate) fn agent_managed_count(
    conn: &Connection,
    agent: &str,
    scope: Option<&str>,
) -> AppResult<usize> {
    let mut stmt = conn.prepare("SELECT pi.physical_key,pi.ownership FROM physical_installations pi
        JOIN agent_consumers ac ON ac.physical_key=pi.physical_key WHERE ac.agent_uuid=?1 AND pi.presence!='uninstalled' AND (?2 IS NULL OR ac.scope=?2)")?;
    let mut count = 0;
    for row in stmt.query_map(params![agent, scope], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (key, ownership) = row?;
        let p = load(conn, &key, &ownership)?;
        let known = p
            .sources
            .iter()
            .filter(|s| s.agent_uuid == agent && scope.is_none_or(|scope| s.scope == scope))
            .collect::<Vec<_>>();
        if p.version != 1
            || (matches!(p.base_ownership.as_deref(), Some("managed" | "adopted"))
                && (known.is_empty() || known.iter().any(|s| !s.is_symlink && !s.read_only)))
        {
            count += 1;
        }
    }
    Ok(count)
}

pub(crate) fn can_prune(conn: &Connection, key: &str) -> AppResult<bool> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT canonical_path,ownership FROM physical_installations WHERE physical_key=?1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((path, ownership)) = row else {
        return Ok(true);
    };
    let policy = load(conn, key, &ownership)?;
    Ok(policy.version == 1
        && !matches!(
            policy.base_ownership.as_deref(),
            Some("managed" | "adopted")
        )
        && !policy.sources.iter().any(|s| s.protects(Path::new(&path)))
        && !policy
            .unverified_roots
            .iter()
            .any(|r| root_aliases_target(&r.root_path, Path::new(&path)))
        && !super::source_registry::mutation_protected(conn,Path::new(&path))?)
}

pub(crate) fn remove_entry(conn:&Connection,key:&str,path:&Path)->AppResult<()> {
    let ownership:String=conn.query_row("SELECT ownership FROM physical_installations WHERE physical_key=?1",[key],|r|r.get(0))?;
    let mut policy=load(conn,key,&ownership)?;
    policy.sources.retain(|s|s.entry_path.as_deref()!=Some(path));save(conn,key,&policy)
}

/// Detect stored permissions even if the display scan has already been removed.
pub(crate) fn changed_permission_roots(conn:&Connection,roots:&[AgentRootSpec])->AppResult<std::collections::BTreeSet<RootIdentity>> {
    let configured:std::collections::BTreeMap<_,_>=roots.iter().map(|r|(RootIdentity::from(r),r)).collect();
    let context=ContextIndex::from_roots(roots);
    let mut changed=super::source_registry::changed_permission_roots(conn,roots)?;
    let mut stmt=conn.prepare("SELECT pi.physical_key,pi.canonical_path,pi.ownership,m.value
        FROM physical_installations pi JOIN app_meta m ON m.key='installation_policy_v1:'||pi.physical_key
        WHERE pi.presence!='uninstalled'")?;
    for row in stmt.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?)))? {
        let (key,path,ownership,raw)=row?;
        let Ok(policy)=serde_json::from_str::<InstallationPolicy>(&raw) else{continue};
        if policy.version!=1 {continue;}
        // Shared aliases/unknown provenance remain protected by their existing guards.
        // Only a direct, formerly protected namespace can loosen in this migration.
        let loosened=ownership=="protected" && policy.unverified_roots.is_empty()
            && !policy.sources.is_empty() && policy.sources.iter().all(|s|s.physical_key==key && !s.is_symlink && !s.read_only)
            && !super::agents::live_path_guard(Path::new(&path)).0
            && !context.namespace_protected(Path::new(&path),&policy.sources);
        for source in &policy.sources {
            if configured.get(&source.root()).is_some_and(|r|loosened || r.read_only!=source.read_only) {changed.insert(source.root());}
        }
    }
    Ok(changed)
}
