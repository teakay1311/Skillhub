use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::core::db::Database;
use crate::core::error::{AppError, AppResult};
use crate::core::fs_atomic::{canonicalize_best_effort, expand_user_path};
use crate::core::models::{AgentDto, InstallRecordDto, ScanRootDto};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentSaveInput {
    pub agent_uuid: Option<String>,
    pub display_name: String,
    pub global_root: String,
    #[serde(default)]
    pub supports_project: bool,
    #[serde(default)]
    pub project_subdir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRootSpec {
    pub agent_uuid: String,
    pub adapter_key: String,
    pub agent_name: String,
    pub path: PathBuf,
    pub scope: String,
    pub project_uuid: Option<String>,
    pub project_path: String,
    pub location_type: String,
    pub read_only: bool,
    pub root_uuid: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct CliProbe {
    pub(crate) state: &'static str,
    pub(crate) version: Option<String>,
    checked_at: Option<Instant>,
}
impl CliProbe {
    fn unknown() -> Self { Self { state: "unverified", version: None, checked_at: None } }
    fn current(&self) -> Self {
        let mut row=self.clone();
        if self.checked_at.is_none_or(|at|at.elapsed()>=Duration::from_secs(60)){row.state="unverified";}
        row
    }
}
/// Known CLI only; nonblocking bounded output prevents inherited pipes from extending the deadline.
pub(crate) fn probe_cli_binary(binary:&std::ffi::OsStr,deadline:Instant)->CliProbe {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;
    let mut command=Command::new(binary);
    command.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    let mut child=match command.spawn(){
        Ok(child)=>child,
        Err(e)=>return CliProbe{state:if e.kind()==std::io::ErrorKind::NotFound{"not_found"}else{"unverified"},version:None,checked_at:Some(Instant::now())},
    };
    // SAFETY: fcntl only changes flags on owned pipe descriptors kept alive by child.
    for fd in [child.stdout.as_ref().unwrap().as_raw_fd(),child.stderr.as_ref().unwrap().as_raw_fd()] {
        let ready=unsafe {let flags=libc::fcntl(fd,libc::F_GETFL);flags>=0&&libc::fcntl(fd,libc::F_SETFL,flags|libc::O_NONBLOCK)>=0};
        if !ready{unsafe{libc::kill(-(child.id() as i32),libc::SIGKILL);}let _=child.kill();let _=child.wait();return CliProbe{state:"unverified",version:None,checked_at:Some(Instant::now())};}
    }
    let mut stdout=Vec::new();let mut stderr=Vec::new();
    fn drain(reader:&mut impl Read,output:&mut Vec<u8>){
        let mut bytes=[0;4096];
        // Bounded work per poll, including a noisy known CLI.
        for _ in 0..16 {match reader.read(&mut bytes){Ok(0)|Err(_)=>break,Ok(n)=>{let keep=n.min(4096-output.len());output.extend_from_slice(&bytes[..keep]);}}}
    }
    loop {
        drain(child.stdout.as_mut().unwrap(),&mut stdout);drain(child.stderr.as_mut().unwrap(),&mut stderr);
        match child.try_wait(){
            Ok(Some(status))=>{
                // A version process must not leave background descendants holding its pipes.
                unsafe {libc::kill(-(child.id() as i32),libc::SIGKILL);}
                drain(child.stdout.as_mut().unwrap(),&mut stdout);drain(child.stderr.as_mut().unwrap(),&mut stderr);
                let version=if status.success(){
                    let text=if stdout.is_empty(){&stderr}else{&stdout};
                    Some(String::from_utf8_lossy(text).lines().next().unwrap_or("installed").trim().chars().take(64).collect::<String>()).map(|v|if v.is_empty(){"installed".into()}else{v})
                }else{None};
                return CliProbe{state:if version.is_some(){"detected"}else{"unverified"},version,checked_at:Some(Instant::now())};
            }
            Ok(None) if Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(10).min(deadline.saturating_duration_since(Instant::now()))),
            _=>{unsafe {libc::kill(-(child.id() as i32),libc::SIGKILL);}let _=child.kill();let _=child.wait();return CliProbe{state:"unverified",version:None,checked_at:Some(Instant::now())};}
        }
    }
}
const CLI_KEYS:[&str;5]=["claude-code","codex","opencode","gemini-cli","hermes"];
#[derive(Default)]
struct CliCache { rows:HashMap<String,CliProbe>,at:Option<Instant>,running:bool }
fn cli_cache()->&'static std::sync::Mutex<CliCache>{
    static C:std::sync::OnceLock<std::sync::Mutex<CliCache>>=std::sync::OnceLock::new();C.get_or_init(Default::default)
}
fn cli_probe_snapshot()->HashMap<String,CliProbe>{
    cli_cache().lock().unwrap().rows.iter().map(|(k,v)|(k.clone(),v.current())).collect()
}
pub(crate) fn probe_cli_queue(keys:Vec<String>,old:&HashMap<String,CliProbe>,probe:impl Fn(&str,Instant)->CliProbe+Sync)->HashMap<String,CliProbe>{
    let mut keys=keys;
    keys.sort_by_key(|k|old.get(k).map(|p|(p.current().state!="unverified",p.checked_at)).unwrap_or((false,None)));
    let queue=std::sync::Mutex::new(std::collections::VecDeque::from(keys));
    let deadline=Instant::now()+Duration::from_secs(4);
    let rows=std::thread::scope(|scope|{
        let work=||{let mut result=Vec::new();loop{
            if Instant::now()>=deadline {break;}
            let Some(key)=queue.lock().unwrap().pop_front()else{break};
            let limit=deadline.min(Instant::now()+Duration::from_secs(2));let mut row=probe(&key,limit);
            if row.version.is_none()&&row.state=="unverified"{row.version=old.get(&key).and_then(|p|p.version.clone());}
            result.push((key,row));
        }result};
        let left=scope.spawn(work);let right=work();left.join().unwrap_or_default().into_iter().chain(right).collect::<HashMap<_,_>>()
    });
    let mut result=rows;
    for key in queue.into_inner().unwrap(){let mut row=old.get(&key).cloned().unwrap_or_else(CliProbe::unknown);row.state="unverified";result.insert(key,row);}
    result
}
fn cached_cli_probes(force:bool)->HashMap<String,CliProbe>{
    let old={let mut cache=cli_cache().lock().unwrap();
        if cache.running||(!force&&cache.at.is_some_and(|at|at.elapsed()<Duration::from_secs(60))){return cache.rows.iter().map(|(k,v)|(k.clone(),v.current())).collect();}
        cache.running=true;cache.rows.clone()
    };
    let rows=probe_cli_queue(CLI_KEYS.iter().map(|k|k.to_string()).collect(),&old,|key,deadline|{
        match binaries_for_adapter(key).first(){Some(binary)=>probe_cli_binary(std::ffi::OsStr::new(binary),deadline),None=>CliProbe::unknown()}
    });
    let mut cache=cli_cache().lock().unwrap();cache.rows=rows.clone();cache.at=Some(Instant::now());cache.running=false;rows
}

fn binaries_for_adapter(adapter_key: &str) -> &'static [&'static str] {
    match adapter_key {
        "claude-code" => &["claude"],
        "codex" => &["codex"],
        "opencode" => &["opencode"],
        "gemini-cli" => &["gemini"],
        "hermes" => &["hermes"],
        _ => &[],
    }
}

pub(crate) fn project_root(base: &Path, sub: &str) -> AppResult<PathBuf> {
    if sub.is_empty() || sub.split('/').any(|s| matches!(s, "" | ".." | ".")) || sub.contains('\\')
    {
        return Err(AppError::validation(
            "Thư mục con của Project không hợp lệ.",
        ));
    }
    let root = canonicalize_best_effort(&base.join(sub));
    if !root.starts_with(base) || root == base {
        return Err(AppError::validation("Thư mục Agent nằm ngoài Project."));
    }
    Ok(root)
}

pub fn project_subdir_for_adapter(adapter_key: &str, caps_json: &str) -> Option<String> {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(caps_json) {
        if let Some(sub) = v.get("project_subdir").and_then(|s| s.as_str()) {
            if !sub.trim().is_empty() {
                return Some(sub.trim().to_string());
            }
        }
    }
    match adapter_key {
        "claude-code" => Some(".claude/skills".into()),
        "codex" => Some(".agents/skills".into()),
        "opencode" => Some(".opencode/skills".into()),
        "gemini-cli" => Some(".gemini/skills".into()),
        _ => None,
    }
}

fn is_forbidden_system_root(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let trimmed = s.trim_end_matches('/');
    matches!(
        trimmed,
        "" | "/"
            | "/System"
            | "/usr"
            | "/bin"
            | "/sbin"
            | "/etc"
            | "/Applications"
            | "/Library"
            | "/var"
            | "/private"
            | "/private/etc"
            | "/private/var"
    )
}

/// Returns all configured agents with live presence, CLI version, and installed count (§6.1, §16.2).
pub fn agents_list(db: &Database, probe_cli: bool) -> AppResult<Vec<AgentDto>> {
    let conn = db.conn.lock().unwrap();
    let mut stmt = conn.prepare(
        "SELECT agent_uuid, adapter_key, display_name, global_root, is_custom, detected, detected_version, ready, capabilities_json
         FROM agents
         ORDER BY is_custom ASC, display_name ASC",
    )?;

    let raw_rows: Vec<(String, String, String, String, bool, bool, Option<String>, bool, String)> = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)? != 0,
                r.get::<_, i64>(5)? != 0,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, i64>(7)? != 0,
                r.get::<_, String>(8)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut counts: HashMap<String, usize> = HashMap::new();
    {
        let mut cstmt = conn.prepare(
            "SELECT ac.agent_uuid, COUNT(DISTINCT ac.physical_key)
             FROM agent_consumers ac
             JOIN physical_installations pi ON pi.physical_key = ac.physical_key
             WHERE pi.presence = 'present' AND ac.availability!='unknown'
             GROUP BY ac.agent_uuid",
        )?;
        let iter = cstmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize)))?;
        for item in iter {
            let (aid, cnt) = item?;
            counts.insert(aid, cnt);
        }
    }
    drop(stmt);
    drop(conn);

    let resolved_roots=authorized_roots(&db.conn.lock().unwrap(),None,true)?;
    let readable_agents=resolved_roots.iter().filter(|r|fs::read_dir(&r.path).is_ok()).map(|r|r.agent_uuid.clone()).collect::<HashSet<_>>();
    let probes=if probe_cli{cached_cli_probes(false)}else{cli_probe_snapshot()};
    let mut out = Vec::with_capacity(raw_rows.len());
    for (agent_uuid, adapter_key, display_name, global_root, is_custom, _detected, mut version, _ready, caps_json) in raw_rows {
        let expanded = expand_user_path(&global_root).unwrap_or_else(|_| PathBuf::from(&global_root));
        let inventory = installed_applications(false);
        let bound=db.get_meta(&format!("agent_application_v1:{agent_uuid}"))?.and_then(|v|serde_json::from_str::<InstalledApplication>(&v).ok());
        let apps: Vec<_> = inventory.iter().filter(|a| adapter_for_app(&a.name, &a.bundle_id) == Some(adapter_key.as_str()) || bound.as_ref().is_some_and(|b|if b.bundle_id.is_empty(){a.path==b.path}else{a.bundle_id==b.bundle_id})).collect();
        let app_detected = !apps.is_empty();
        let probe=probes.get(&adapter_key).cloned().unwrap_or_else(CliProbe::unknown).current();
        let cli_probe_state=if is_custom{"unverified"}else{probe.state}.to_string();
        let cli_detected=cli_probe_state=="detected";
        let historical_version=version.take();
        version=if cli_detected{probe.version.clone()}else{None};
        let skills_readable = readable_agents.contains(&agent_uuid);
        let detected = app_detected || cli_detected;
        // Existing writable directories and creatable parents are independent of installed-app evidence.
        let primary=canonicalize_best_effort(&expanded);
        let protected=resolved_roots.iter().filter(|r|r.agent_uuid==agent_uuid && r.scope=="Global" && r.path==primary).any(|r|r.read_only);
        let install_ready = !protected && !live_path_guard(&primary).0
            && (primary.is_dir() || primary.parent().is_some_and(|p|p.is_dir() && !live_path_guard(p).0));
        let ready = install_ready;
        let mut evidence: Vec<String> = apps.iter().map(|a|a.path.clone()).collect();
        if cli_detected { evidence.push(format!("CLI: {}", binaries_for_adapter(&adapter_key).join(", "))); }
        if skills_readable { evidence.push(expanded.to_string_lossy().into_owned()); }
        let supports_project = serde_json::from_str::<serde_json::Value>(&caps_json)
            .ok()
            .and_then(|v| v.get("supports_project").and_then(|b| b.as_bool()))
            .unwrap_or(!is_custom);

        if probe_cli {
            let conn = db.conn.lock().unwrap();
            let _ = conn.execute(
                "UPDATE agents SET detected = ?1, detected_version = ?2, ready = ?3 WHERE agent_uuid = ?4",
                params![if detected { 1 } else { 0 }, if cli_probe_state=="not_found"{None}else{version.clone().or(historical_version)}, if ready { 1 } else { 0 }, agent_uuid],
            );
        }

        out.push(AgentDto {
            cli_probe_state, app_detected, cli_detected, skills_readable, install_ready, evidence,
            installed_count: *counts.get(&agent_uuid).unwrap_or(&0),
            agent_uuid,
            adapter_key,
            display_name,
            global_root,
            is_custom,
            detected,
            detected_version: version,
            ready,
            supports_project,
        });
    }

    Ok(out)
}

/// Creates a custom agent or updates an agent's display name / path (§6.1, §16.2, GAP-04).
/// Blocks changing global_root while active installations exist at the old root.
pub fn agent_save(db: &Database, input: AgentSaveInput) -> AppResult<AgentDto> {
    agent_save_with_application(db,input,None)
}

pub fn agent_save_with_application(db:&Database,input:AgentSaveInput,application_path:Option<&str>)->AppResult<AgentDto>{
    let application=application_path.map(|path|installed_applications(false).into_iter().find(|a|a.path==path).ok_or_else(||AppError::validation("Ứng dụng không còn trong danh sách phát hiện; hãy phát hiện lại."))).transpose()?;

    let display_name = input.display_name.trim().to_string();
    if display_name.is_empty() || display_name.chars().count() > 80 {
        return Err(AppError::validation_field(
            "display_name",
            "Tên AI Agent phải từ 1 đến 80 ký tự.",
        ));
    }

    if let Some(sub) = input.project_subdir.as_deref().filter(|s| !s.is_empty()) {
        if sub.trim() != sub {
            return Err(AppError::validation(
                "Đường dẫn Project có khoảng trắng thừa.",
            ));
        }
        project_root(Path::new("/"), sub)?;
    }
    let raw_root = input.global_root.trim().to_string();
    if raw_root.is_empty() {
        return Err(AppError::validation_field(
            "global_root",
            "Vui lòng nhập đường dẫn thư mục skill của AI Agent.",
        ));
    }
    let expanded = expand_user_path(&raw_root)?;
    let normalized = canonicalize_best_effort(&expanded);
    if is_forbidden_system_root(&normalized) {
        return Err(AppError::validation_field(
            "global_root",
            "Không thể chọn thư mục gốc của hệ điều hành làm thư mục skill.",
        ));
    }

    let mut guard = db.conn.lock().unwrap();
    let conn = guard.transaction()?;
    super::folder_store::reject_active_overlap(&conn,&normalized)?;
    let duplicate = {
        let mut stmt = conn.prepare("SELECT agent_uuid,display_name FROM agents")?;
        let names = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut duplicate = false;
        for row in names {
            let (id, name) = row?;
            if Some(&id) != input.agent_uuid.as_ref()
                && crate::core::validation::normalize_key(&display_name)
                    == crate::core::validation::normalize_key(&name)
            {
                duplicate = true;
                break;
            }
        }
        duplicate
    };
    if duplicate {
        return Err(AppError::validation_field(
            "display_name",
            "Tên AI Agent đã tồn tại.",
        ));
    }

    if let Some(ref agent_uuid) = input.agent_uuid {
        let existing: Option<(String, String, bool, String)> = conn
            .query_row(
                "SELECT adapter_key, global_root, is_custom, capabilities_json FROM agents WHERE agent_uuid = ?1",
                params![agent_uuid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?)),
            )
            .optional()?;
        let (adapter_key, old_root, is_custom, old_caps) =
            existing.ok_or_else(|| AppError::not_found("Không tìm thấy AI Agent cần cập nhật."))?;

        let old_norm = canonicalize_best_effort(&expand_user_path(&old_root).unwrap_or_else(|_| PathBuf::from(&old_root)));
        if old_norm != normalized {
            // §6.1: Block changing path while active installations exist at the old root
            let active_cnt = super::source_policy::agent_managed_count(&conn, agent_uuid, Some("Global"))?;
            if active_cnt > 0 {
                return Err(AppError::validation_field(
                    "global_root",
                    format!(
                        "Không thể đổi đường dẫn Global khi đang có {} bản cài đang hoạt động ở thư mục cũ. Hãy gỡ cài đặt hoặc di chuyển trước.",
                        active_cnt
                    ),
                ));
            }
            super::source_policy::preserve_agent_scope(&conn, agent_uuid, "Global")?;
        }

        let caps_json = if is_custom && input.project_subdir.is_some() {
            serde_json::json!({
                "supports_project": input.supports_project,
                "project_subdir": input.project_subdir.as_deref().unwrap_or("")
            })
            .to_string()
        } else {
            old_caps
        };

        conn.execute(
            "UPDATE agents SET display_name = ?1, global_root = ?2, capabilities_json = ?3, ready = 1 WHERE agent_uuid = ?4",
            params![display_name, raw_root, caps_json, agent_uuid],
        )?;

        if is_custom && old_norm != normalized {
            // Keep custom Global root synced in scan_roots (GAP-04)
            let canonical_str = normalized.to_string_lossy().to_string();
            conn.execute(
                "DELETE FROM scan_roots WHERE agent_uuid = ?1 AND scope = 'Global' AND canonical_path=?2",
                params![agent_uuid,old_norm.to_string_lossy()],
            )?;
            conn.execute(
                "INSERT OR IGNORE INTO scan_roots (root_uuid, agent_uuid, scope, project_uuid, canonical_path, enabled, permission_state)
                 VALUES (?1, ?2, 'Global', NULL, ?3, 1, 'ok')",
                params![uuid::Uuid::new_v4().to_string(), agent_uuid, canonical_str],
            )?;
        }
        if old_norm != normalized { super::source_registry::configuration_changed(&conn,agent_uuid,"Global")?; }

        if let Some(app)=&application{conn.execute("INSERT INTO app_meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![format!("agent_application_v1:{agent_uuid}"),serde_json::to_string(app)?])?;}
        conn.commit()?;
        drop(guard);
        db.append_log(
            "agent_edit",
            "Đã cập nhật AI Agent",
            &format!("{} ({}) -> {}", display_name, adapter_key, raw_root),
        )?;
        let list = agents_list(db, false)?;
        return list
            .into_iter()
            .find(|a| &a.agent_uuid == agent_uuid)
            .ok_or_else(|| AppError::internal("Không thể đọc lại AI Agent sau khi lưu."));
    }

    // Create new custom:<uuid> agent
    let agent_uuid = uuid::Uuid::new_v4().to_string();
    let adapter_key = format!("custom:{}", agent_uuid);
    let caps_json = serde_json::json!({
        "supports_project": input.supports_project,
        "project_subdir": input.project_subdir.as_deref().unwrap_or("")
    })
    .to_string();
    let detected = normalized.exists();

    conn.execute(
        "INSERT INTO agents (agent_uuid, adapter_key, display_name, global_root, is_custom, detected, ready, capabilities_json)
         VALUES (?1, ?2, ?3, ?4, 1, ?5, 1, ?6)",
        params![
            agent_uuid,
            adapter_key,
            display_name,
            raw_root,
            if detected { 1 } else { 0 },
            caps_json
        ],
    )?;

    // Register custom Global root in scan_roots immediately (GAP-04)
    conn.execute(
        "INSERT OR IGNORE INTO scan_roots (root_uuid, agent_uuid, scope, project_uuid, canonical_path, enabled, permission_state)
         VALUES (?1, ?2, 'Global', NULL, ?3, 1, 'ok')",
        params![
            uuid::Uuid::new_v4().to_string(),
            agent_uuid,
            normalized.to_string_lossy().to_string()
        ],
    )?;
    if let Some(app)=&application{conn.execute("INSERT INTO app_meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![format!("agent_application_v1:{agent_uuid}"),serde_json::to_string(app)?])?;}
    conn.commit()?;
    drop(guard);

    db.append_log(
        "agent_add",
        "Đã thêm AI Agent tùy chỉnh",
        &format!("{} -> {}", display_name, raw_root),
    )?;

    let list = agents_list(db, false)?;
    list.into_iter()
        .find(|a| a.agent_uuid == agent_uuid)
        .ok_or_else(|| AppError::internal("Không thể đọc lại AI Agent mới tạo."))
}

pub fn agent_delete(
    db: &Database,
    ops: &crate::core::ops::OperationManager,
    agent_uuid: &str,
) -> AppResult<()> {
    let _data = ops
        .dataset_lock_sync
        .try_lock()
        .map_err(|_| AppError::validation("Đang quét hoặc tiếp quản Skill. Vui lòng thử lại."))?;
    let mut guard = db.conn.lock().unwrap();
    let conn = guard.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let is_custom: Option<bool> = conn
        .query_row(
            "SELECT is_custom FROM agents WHERE agent_uuid = ?1",
            params![agent_uuid],
            |r| Ok(r.get::<_, i64>(0)? != 0),
        )
        .optional()?;
    match is_custom {
        None => return Err(AppError::not_found("Không tìm thấy AI Agent.")),
        Some(false) => {
            return Err(AppError::validation(
                "Không thể xóa AI Agent mặc định của hệ thống.",
            ))
        }
        Some(true) => {}
    }

    let active_cnt = super::source_policy::agent_managed_count(&conn, agent_uuid, None)?;
    if active_cnt > 0 {
        return Err(AppError::validation(format!(
            "Không thể xóa AI Agent khi còn {} bản cài đặt đang quản lý. Hãy gỡ cài đặt trước.",
            active_cnt
        )));
    }

    let name: String = conn.query_row(
        "SELECT display_name FROM agents WHERE agent_uuid=?1",
        [agent_uuid],
        |r| r.get(0),
    )?;
    let mut keys = {
        let mut stmt = conn.prepare(
            "SELECT physical_key FROM agent_consumers WHERE agent_uuid=?1
             UNION SELECT physical_key FROM observations WHERE root_uuid IN
             (SELECT root_uuid FROM scan_roots WHERE agent_uuid=?1)",
        )?;
        let rows = stmt.query_map([agent_uuid], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    // Deletion must also work for disabled/unavailable roots. Read only this
    // Agent's stored root context without requiring successful scan authorization.
    let roots = {
        let mut stmt = conn.prepare(
            "SELECT global_root,'Global','' FROM agents WHERE agent_uuid=?1
             UNION SELECT sr.canonical_path,sr.scope,COALESCE(p.canonical_path,'')
             FROM scan_roots sr LEFT JOIN projects p ON p.project_uuid=sr.project_uuid
             WHERE sr.agent_uuid=?1",
        )?;
        let rows = stmt.query_map([agent_uuid], |r| {
            let raw: String = r.get(0)?;
            let path = expand_user_path(&raw).unwrap_or_else(|_| PathBuf::from(&raw));
            Ok((
                canonicalize_best_effort(&path),
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let cache_keys =
        super::scanner::invalidate_agent_sources(&conn, agent_uuid, &name, &keys, &roots)?;
    keys.extend(cache_keys);
    keys.sort();
    keys.dedup();
    for key in &keys { super::source_policy::preserve_context(&conn, key)?; }
    conn.execute(
        "DELETE FROM agent_consumers WHERE agent_uuid = ?1",
        params![agent_uuid],
    )?;
    conn.execute(
        "DELETE FROM scan_roots WHERE agent_uuid = ?1",
        params![agent_uuid],
    )?;
    conn.execute(
        "DELETE FROM agents WHERE agent_uuid = ?1",
        params![agent_uuid],
    )?;
    conn.execute("DELETE FROM app_meta WHERE key=?1",[format!("agent_application_v1:{agent_uuid}")])?;
    for key in keys {
        let names: Vec<String> = {
            let mut stmt = conn.prepare("SELECT DISTINCT a.display_name FROM agent_consumers ac
                JOIN agents a ON a.agent_uuid=ac.agent_uuid WHERE ac.physical_key=?1 ORDER BY a.display_name")?;
            let rows = stmt.query_map([&key], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        if names.is_empty() {
            conn.execute("DELETE FROM observations WHERE physical_key=?1", [&key])?;
        } else {
            conn.execute(
                "UPDATE observations SET agents_json=?1 WHERE physical_key=?2",
                params![serde_json::to_string(&names)?, key],
            )?;
        }
        if super::source_policy::can_prune(&conn, &key)? {
        let removed = conn.execute(
            "DELETE FROM physical_installations WHERE physical_key=?1
             AND ownership IN ('unmanaged','protected')
             AND NOT EXISTS(SELECT 1 FROM agent_consumers WHERE physical_key=?1)
             AND NOT EXISTS(SELECT 1 FROM observations WHERE physical_key=?1)",
            [&key],
        )?;
        if removed > 0 { super::source_policy::forget(&conn, &key)?; }
        }
    }
    conn.execute("INSERT INTO logs(timestamp,op_type,title,message) VALUES (?1,'agent_delete','Đã xóa AI Agent tùy chỉnh',?2)",
        params![chrono::Utc::now().to_rfc3339(), agent_uuid])?;
    conn.commit()?;
    Ok(())
}

/// Lists all registered scan roots (projects and custom roots).
pub fn scan_roots_list(db: &Database) -> AppResult<Vec<ScanRootDto>> {
    let conn = db.conn.lock().unwrap();
    let mut stmt = conn.prepare(
        "SELECT sr.root_uuid, sr.agent_uuid, a.display_name, sr.scope, sr.project_uuid, sr.canonical_path, sr.enabled, sr.permission_state, COALESCE(p.canonical_path,'')
         FROM scan_roots sr
         JOIN agents a ON a.agent_uuid = sr.agent_uuid
         LEFT JOIN projects p ON p.project_uuid=sr.project_uuid
         ORDER BY sr.scope ASC, a.display_name ASC, sr.canonical_path ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let scope:String=r.get(3)?;let path:String=r.get(5)?;let project:String=r.get(8)?;
            let canonical=canonicalize_best_effort(Path::new(&path));
            let denied=scope=="Project" && (project.is_empty() || canonical==Path::new(&project) || !canonical.starts_with(Path::new(&project)));
            Ok(ScanRootDto {
                root_uuid: r.get(0)?,
                agent_uuid: r.get(1)?,
                agent_name: r.get(2)?,
                scope: r.get(3)?,
                project_uuid: r.get(4)?,
                canonical_path: r.get(5)?,
                enabled: r.get::<_, i64>(6)? != 0,
                permission_state: if denied {"denied".into()} else {r.get(7)?},
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Adds an authorized project directory or explicit scan root (§7.1, §16.2).
pub fn scan_root_add(
    db: &Database,
    raw_path: &str,
    scope: &str,
    agent_uuid: Option<&str>,
) -> AppResult<Vec<ScanRootDto>> {
    if !matches!(scope,"Global"|"Project") {return Err(AppError::validation("Phạm vi quét không hợp lệ."));}
    let expanded = expand_user_path(raw_path.trim())?;
    let canonical = canonicalize_best_effort(&expanded);
    super::folder_store::reject_active_overlap(&db.conn.lock().unwrap(),&canonical)?;
    if is_forbidden_system_root(&canonical) {
        return Err(AppError::validation("Không thể thêm thư mục hệ thống làm phạm vi quét."));
    }
    let canonical_str = canonical.to_string_lossy().to_string();
    let now = Utc::now().to_rfc3339();

    let mut guard = db.conn.lock().unwrap();
    let conn = guard.transaction()?;
    let mut added = Vec::new();

    if !matches!(scope, "Global" | "Project") {
        return Err(AppError::validation("Phạm vi quét không hợp lệ."));
    }
    if let Some(aid) = agent_uuid {
        let caps: String = conn.query_row(
            "SELECT capabilities_json FROM agents WHERE agent_uuid=?1", [aid], |r| r.get(0),
        ).optional()?.ok_or_else(|| AppError::not_found("Không tìm thấy AI Agent."))?;
        if scope == "Project" && !serde_json::from_str::<serde_json::Value>(&caps)
            .ok().and_then(|v| v.get("supports_project")?.as_bool()).unwrap_or(false) {
            return Err(AppError::validation("AI Agent này chỉ hỗ trợ phạm vi Global."));
        }
    }

    if scope == "Project" {
        let project_name = canonical
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project")
            .to_string();
        let existing_proj: Option<String> = conn
            .query_row(
                "SELECT project_uuid FROM projects WHERE canonical_path = ?1",
                params![canonical_str],
                |r| r.get(0),
            )
            .optional()?;
        let project_uuid = match existing_proj {
            Some(id) => id,
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO projects (project_uuid, display_name, canonical_path, created_at) VALUES (?1, ?2, ?3, ?4)",
                    params![id, project_name, canonical_str, now],
                )?;
                id
            }
        };

        // Attach project skill subdirs for built-in (or selected) agents that support Project scope
        let mut stmt = conn.prepare(
            "SELECT agent_uuid, adapter_key, display_name, capabilities_json FROM agents",
        )?;
        let agents: Vec<(String, String, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<Vec<_>, _>>()?;

        for (aid, akey, aname, caps) in agents {
            if let Some(target_aid) = agent_uuid {
                if target_aid != aid {
                    continue;
                }
            }
            let supports = serde_json::from_str::<serde_json::Value>(&caps)
                .ok()
                .and_then(|v| v.get("supports_project").and_then(|b| b.as_bool()))
                .unwrap_or(false);
            if !supports {
                if agent_uuid.is_some() {return Err(AppError::validation("Agent này chỉ hỗ trợ phạm vi Global."));}
                continue;
            }
            let Some(sub) = project_subdir_for_adapter(&akey, &caps) else {
                if agent_uuid.is_some() {return Err(AppError::validation("Agent chưa khai báo đường dẫn Project."));}
                continue;
            };
            let root_path = project_root(&canonical, &sub)?;
            let root_str = root_path.to_string_lossy().to_string();
            if conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM scan_roots WHERE agent_uuid=?1 AND canonical_path=?2)",
                params![aid, root_str],
                |r| r.get::<_, bool>(0),
            )? {
                continue;
            }
            let root_uuid = uuid::Uuid::new_v4().to_string();
            conn.execute(
                "INSERT OR IGNORE INTO scan_roots (root_uuid, agent_uuid, scope, project_uuid, canonical_path, enabled, permission_state)
                 VALUES (?1, ?2, 'Project', ?3, ?4, 1, 'ok')",
                params![root_uuid, aid, project_uuid, root_str],
            )?;
            added.push(ScanRootDto {
                root_uuid,
                agent_uuid: aid,
                agent_name: aname,
                scope: "Project".into(),
                project_uuid: Some(project_uuid.clone()),
                canonical_path: root_str,
                enabled: true,
                permission_state: "ok".into(),
            });
        }
    } else {
        let target_aid = match agent_uuid {
            Some(id) => id.to_string(),
            None => conn
                .query_row("SELECT agent_uuid FROM agents ORDER BY is_custom ASC LIMIT 1", [], |r| {
                    r.get::<_, String>(0)
                })?,
        };
        let aname: String = conn.query_row(
            "SELECT display_name FROM agents WHERE agent_uuid = ?1",
            params![target_aid],
            |r| r.get(0),
        )?;
        if conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM scan_roots WHERE agent_uuid=?1 AND canonical_path=?2)",
            params![target_aid, canonical_str],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(added);
        }
        let root_uuid = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT OR IGNORE INTO scan_roots (root_uuid, agent_uuid, scope, project_uuid, canonical_path, enabled, permission_state)
             VALUES (?1, ?2, 'Global', NULL, ?3, 1, 'ok')",
            params![root_uuid, target_aid, canonical_str],
        )?;
        added.push(ScanRootDto {
            root_uuid,
            agent_uuid: target_aid,
            agent_name: aname,
            scope: "Global".into(),
            project_uuid: None,
            canonical_path: canonical_str,
            enabled: true,
            permission_state: "ok".into(),
        });
    }
    if added.is_empty() {return Ok(added);}
    conn.commit()?;
    drop(guard);

    db.append_log("scan_root_add", "Đã thêm thư mục quét", raw_path)?;
    Ok(added)
}

pub fn scan_root_remove(db: &Database, root_uuid: &str) -> AppResult<()> {
    let mut guard = db.conn.lock().unwrap();
    let conn = guard.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let source: Option<(Option<String>,String)> = conn.query_row(
        "SELECT agent_uuid,scope FROM scan_roots WHERE root_uuid=?1", [root_uuid], |r| Ok((r.get(0)?,r.get(1)?))).optional()?;
    if let Some((Some(agent), scope)) = &source { super::source_policy::preserve_agent_scope(&conn, agent, scope)?; }
    let changed = conn.execute("DELETE FROM scan_roots WHERE root_uuid = ?1", params![root_uuid])?;
    if changed == 0 {
        return Err(AppError::not_found("Không tìm thấy thư mục quét cần xóa."));
    }
    if let Some((Some(agent),scope)) = &source {super::source_registry::configuration_changed(&conn,agent,scope)?;}
    conn.commit()?;
    Ok(())
}

/// Resolves all physical roots to scan (including built-in shared/read-only roots, custom Global roots GAP-04, and project roots).
pub fn collect_authorized_scan_roots(
    db: &Database,
    filter_agent_uuids: Option<&[String]>,
    include_projects: bool,
) -> AppResult<Vec<AgentRootSpec>> {
    let conn = db.conn.lock().unwrap();
    authorized_roots(&conn, filter_agent_uuids, include_projects)
}

pub(crate) fn authorized_roots(
    conn: &rusqlite::Connection,
    filter_agent_uuids: Option<&[String]>,
    include_projects: bool,
) -> AppResult<Vec<AgentRootSpec>> {
    let mut stmt = conn.prepare(
        "SELECT agent_uuid, adapter_key, display_name, global_root, is_custom, capabilities_json FROM agents",
    )?;
    let agents: Vec<(String, String, String, String, bool, String)> = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, i64>(4)? != 0,
                r.get(5)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let filter_set: Option<HashSet<String>> =
        filter_agent_uuids.map(|s| s.iter().cloned().collect());

    let mut specs = Vec::new();
    let mut seen_key: HashSet<(String, String)> = HashSet::new();

    for (aid, akey, aname, groot, _is_custom, _caps) in &agents {
        if let Some(ref fs) = filter_set {
            if !fs.is_empty() && !fs.contains(aid) && !fs.contains(akey) && !fs.contains(aname) {
                continue;
            }
        }
        let primary = canonicalize_best_effort(
            &expand_user_path(groot).unwrap_or_else(|_| PathBuf::from(groot)),
        );
        if seen_key.insert((aid.clone(), primary.to_string_lossy().to_string())) {
            specs.push(AgentRootSpec {
                agent_uuid: aid.clone(),
                adapter_key: akey.clone(),
                agent_name: aname.clone(),
                path: primary,
                scope: "Global".into(),
                project_uuid: None,
                project_path: String::new(),
                location_type: "personal".into(),
                read_only: false,
                root_uuid: None,
            });
        }

        // Secondary shared / system roots per §16.2
        let extra: Vec<(&str, &str, bool)> = match akey.as_str() {
            "codex" => vec![("/etc/codex/skills", "system", true)],
            "opencode" => vec![
                ("~/.claude/skills", "personal", false),
                ("~/.agents/skills", "personal", false),
            ],
            "gemini-cli" => vec![("~/.agents/skills", "personal", false)],
            _ => vec![],
        };
        for (raw, loc_type, ro) in extra {
            let p = canonicalize_best_effort(
                &expand_user_path(raw).unwrap_or_else(|_| PathBuf::from(raw)),
            );
            if seen_key.insert((aid.clone(), p.to_string_lossy().to_string())) {
                specs.push(AgentRootSpec {
                    agent_uuid: aid.clone(),
                    adapter_key: akey.clone(),
                    agent_name: aname.clone(),
                    path: p,
                    scope: "Global".into(),
                    project_uuid: None,
                    project_path: String::new(),
                    location_type: loc_type.into(),
                    read_only: ro,
                    root_uuid: None,
                });
            }
        }
    }

    // Registered scan_roots (custom roots & authorized projects)
    let mut rstmt = conn.prepare(
        "SELECT sr.root_uuid, sr.agent_uuid, a.adapter_key, a.display_name, sr.scope, sr.project_uuid,
                COALESCE(p.canonical_path, ''), sr.canonical_path
         FROM scan_roots sr
         JOIN agents a ON a.agent_uuid = sr.agent_uuid
         LEFT JOIN projects p ON p.project_uuid = sr.project_uuid
         WHERE sr.enabled = 1",
    )?;
    let reg_rows: Vec<(String, String, String, String, String, Option<String>, String, String)> = rstmt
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
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    for (root_uuid, aid, akey, aname, scope, proj_uuid, proj_path, cpath) in reg_rows {
        if scope == "Project" && !include_projects {
            continue;
        }
        if let Some(ref fs) = filter_set {
            if !fs.is_empty() && !fs.contains(&aid) && !fs.contains(&akey) && !fs.contains(&aname) {
                continue;
            }
        }
        let p = canonicalize_best_effort(
            &expand_user_path(&cpath).unwrap_or_else(|_| PathBuf::from(&cpath)),
        );
        if scope == "Project"
            && (proj_path.is_empty()
                || !p.starts_with(Path::new(&proj_path))
                || p == Path::new(&proj_path))
        {
            continue; // Deny this root without revoking independent authorized roots.
        }
        if seen_key.insert((aid.clone(), p.to_string_lossy().to_string())) {
            specs.push(AgentRootSpec {
                agent_uuid: aid,
                adapter_key: akey,
                agent_name: aname,
                path: p,
                scope,
                project_uuid: proj_uuid,
                project_path: proj_path,
                location_type: "personal".into(),
                read_only: false,
                root_uuid: Some(root_uuid),
            });
        }
    }

    for root in &mut specs {
        let (protected,kind)=source_root_namespace(&root.path,root.read_only);
        root.read_only=protected;
        if protected {root.location_type=kind.into();}
    }
    // Derived categories inherit the declared source context; category names are payload.
    // A categorized adapter authorizes direct parents only; existing entry.parent()==root guards remain intact.
    let mut derived = Vec::new();
    for spec in &specs {
        if spec.adapter_key == "hermes" { expand_categories(spec, &mut derived); }
    }
    specs.extend(derived);
    Ok(specs)
}

/// Reads `~/.codex/config.toml` strictly READ-ONLY to identify disabled skills (§16.2, AC69).
/// Never modifies config.toml.
pub fn read_codex_disabled_skills(codex_config_override: Option<&Path>) -> HashSet<String> {
    let mut disabled = HashSet::new();
    let config_path = match codex_config_override {
        Some(p) => p.to_path_buf(),
        None => match expand_user_path("~/.codex/config.toml") {
            Ok(p) => p,
            Err(_) => return disabled,
        },
    };
    let Ok(content) = fs::read_to_string(&config_path) else {
        return disabled;
    };
    let Ok(value) = toml::from_str::<toml::Value>(&content) else {
        return disabled;
    };
    if let Some(entries) = value
        .get("skills")
        .and_then(|s| s.get("config"))
        .and_then(|c| c.as_array())
    {
        for entry in entries {
            let enabled = entry
                .get("enabled")
                .and_then(|b| b.as_bool())
                .unwrap_or(true);
            let key = if let Some(path) = entry.get("path").and_then(|v| v.as_str()) {
                expand_user_path(path).ok().map(|p| canonicalize_best_effort(&p).to_string_lossy().into_owned())
            } else {entry.get("name").and_then(|v|v.as_str()).map(|name|name.trim().to_lowercase())};
            if let Some(key) = key {
                if enabled {disabled.remove(&key);} else {disabled.insert(key);}
            }
        }
    }
    disabled
}

/// Checks if a directory path is considered protected/read-only per §16.2 & §16.3.
pub(crate) fn source_namespace(path: &Path, explicit_read_only: bool) -> (bool, &'static str) {
    if explicit_read_only {
        return (true, "system");
    }
    let lower = format!("{}/", path.to_string_lossy().to_lowercase());
    if lower.starts_with("/private/etc/codex/")
        || lower.starts_with("/etc/codex/")
        || lower.starts_with("/library/")
    {
        return (true, "system");
    }
    namespace_routes(path).into_iter().next().unwrap_or((false,"personal"))
}

// Match adjacent route components. .codex/worktrees/.../skills is not .codex/skills.
fn namespace_routes(path:&Path)->Vec<(bool,&'static str)> {
    let lower=path.to_string_lossy().to_lowercase();
    let parts:Vec<_>=lower.split('/').filter(|p|!p.is_empty()).collect();
    let mut routes=Vec::new();
    for (i,part) in parts.iter().enumerate() {
        let namespace=matches!(*part,".claude"|".codex"|".agents"|".gemini"|".hermes")
            || (*part=="opencode" && i>0 && parts[i-1]==".config");
        let Some(branch)=parts.get(i+1).filter(|_|namespace) else{continue};
        match *branch {
            "skills"=>routes.push((false,"personal")),
            "plugins"|"extensions"=>routes.push((true,"plugin")),
            "enterprise"|"managed"=>routes.push((true,"enterprise")),
            "bundled"|"builtin"=>routes.push((true,"bundled")),
            _=>{}
        }
    }
    routes
}

/// A declared root is a source context of its own. Ancestor protected routes win;
/// unlike a payload path, the declared root may establish a nested Agent source.
pub(crate) fn source_root_namespace(root:&Path,explicit_read_only:bool)->(bool,&'static str) {
    let base=source_namespace(root,explicit_read_only);
    if base.0 {return base;}
    namespace_routes(root).into_iter().find(|r|r.0).unwrap_or(base)
}

impl AgentRootSpec {
    pub(crate) fn namespace_for(&self,entry:&Path)->Option<(bool,&'static str)> {
        if !entry.starts_with(&self.path) {return None;}
        if self.scope=="Project" && (self.project_path.is_empty()
            || self.path==Path::new(&self.project_path)
            || !self.path.starts_with(Path::new(&self.project_path))) {return None;}
        // authorized_roots resolves namespace once, before any binding/payload loop.
        let kind=match self.location_type.as_str(){"plugin"=>"plugin","enterprise"=>"enterprise","bundled"=>"bundled",_=>if self.read_only{"system"}else{"personal"}};
        Some((self.read_only,kind))
    }
}

/// OS permissions remain a live guard, not a persisted source-namespace change.
pub fn is_protected_path(path:&Path,explicit_read_only:bool)->(bool,&'static str) {
    let namespace=source_namespace(path,explicit_read_only);
    if namespace.0 {return namespace;}
    live_path_guard(path)
}

/// Live system/OS protection is independent of namespace names inside payloads.
pub(crate) fn live_path_guard(path:&Path)->(bool,&'static str) {
    let lower=format!("{}/",path.to_string_lossy().to_lowercase());
    if lower.starts_with("/library/") || lower.starts_with("/etc/codex/") || lower.starts_with("/private/etc/codex/") {return (true,"system");}
    // Check OS read-only permission on the directory or its parent
    if let Ok(meta) = fs::metadata(path) {
        if meta.permissions().readonly() {
            return (true, "system");
        }
    } else if let Some(parent) = path.parent() {
        if let Ok(meta) = fs::metadata(parent) {
            if meta.permissions().readonly() {
                return (true, "system");
            }
        }
    }
    (false, "personal")
}

/// Lists all tracked physical installations joined with agent consumers (including orphan installs after purge §22.3).
pub fn installations_list(db: &Database) -> AppResult<Vec<InstallRecordDto>> {
    let conn = db.conn.lock().unwrap();
    let mut stmt = conn.prepare(
        "SELECT pi.physical_key, pi.canonical_path, pi.owner_skill_uuid, pi.owner_snapshot_name,
                ac.agent_uuid, a.display_name, ac.scope, ac.project_uuid, COALESCE(p.canonical_path, ''),
                pi.ownership, pi.presence, pi.integrity, pi.safety, ac.availability, pi.observed_hash
         FROM physical_installations pi
         JOIN agent_consumers ac ON ac.physical_key = pi.physical_key
         JOIN agents a ON a.agent_uuid = ac.agent_uuid
         LEFT JOIN projects p ON p.project_uuid = ac.project_uuid
         WHERE pi.presence != 'uninstalled'
         ORDER BY a.display_name ASC, pi.canonical_path ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let integrity: String = r.get(11)?;
            let presence: String = r.get(10)?;
            let safety: String = r.get(12)?;
            let availability: String = r.get(13)?;
            let status = if availability=="unknown" || presence != "present" || safety != "valid" || integrity == "modified" {
                "conflict".to_string()
            } else if integrity == "old" {
                "update".to_string()
            } else {
                "ok".to_string()
            };
            Ok(InstallRecordDto {
                physical_key: r.get(0)?,
                canonical_path: r.get(1)?,
                owner_skill_uuid: r.get(2)?,
                owner_snapshot_name: r.get(3)?,
                agent_uuid: r.get(4)?,
                agent_name: r.get(5)?,
                scope: r.get(6)?,
                project_uuid: r.get(7)?,
                project_path: r.get(8)?,
                ownership: r.get(9)?,
                presence,
                integrity,
                safety,
                availability,
                observed_hash: r.get(14)?,
                status,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod review_regressions {
    use super::*;
    #[test]
    fn rename_preserves_custom_roots_and_project_capabilities() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Database::open(&tmp.path().join("db")).unwrap();
        let input = AgentSaveInput {
            agent_uuid: None,
            display_name: "QA".into(),
            global_root: tmp.path().join("agent").to_string_lossy().into_owned(),
            supports_project: true,
            project_subdir: Some(".qa/skills".into()),
        };
        let agent = agent_save(&db, input.clone()).unwrap();
        let extra = tmp.path().join("other");
        let add = || {
            scan_root_add(
                &db,
                extra.to_str().unwrap(),
                "Global",
                Some(&agent.agent_uuid),
            )
            .unwrap()
        };
        assert_eq!(add().len(), 1);
        assert!(add().is_empty());
        let app_key=format!("agent_application_v1:{}",agent.agent_uuid);
        db.set_meta(&app_key,"{\"path\":\"/Applications/Future Agent.app\",\"bundle_id\":\"qa.future.agent\"}").unwrap();
        let edited = agent_save(
            &db,
            AgentSaveInput {
                agent_uuid: Some(agent.agent_uuid.clone()),
                display_name: "Renamed".into(),
                project_subdir: None,
                ..input
            },
        )
        .unwrap();
        assert!(edited.supports_project);
        assert!(db.get_meta(&app_key).unwrap().unwrap().contains("qa.future.agent"));
        assert_eq!(
            scan_roots_list(&db)
                .unwrap()
                .iter()
                .filter(|r| r.agent_uuid == agent.agent_uuid)
                .count(),
            2
        );
        let project = tmp.path().canonicalize().unwrap().join("project");
        fs::create_dir(&project).unwrap();
        std::os::unix::fs::symlink(tmp.path(), project.join("outside")).unwrap();
        for sub in ["../outside", "/outside", "outside/skills"] {
            assert!(project_root(&project, sub).is_err());
        }
        assert_eq!(
            project_root(&project, ".qa/skills").unwrap(),
            project.join(".qa/skills")
        );
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApplication {
    pub name: String,
    pub bundle_id: String,
    pub path: String,
    pub adapter_key: Option<String>,
}

fn adapter_for_app(name: &str, bundle: &str) -> Option<&'static str> {
    let n = name.to_lowercase(); let b = bundle.to_lowercase();
    if n == "hermes" || n == "hermes agent" || b.contains("hermes") { Some("hermes") }
    else if n == "codex" || b == "com.openai.codex" { Some("codex") }
    else if n == "claude" || b == "com.anthropic.claudefordesktop" { Some("claude-code") }
    else if n == "opencode" || b.contains("opencode") { Some("opencode") }
    else { None }
}

pub fn inventory_at(roots: &[PathBuf]) -> Vec<InstalledApplication> {
    let mut out=Vec::new();
    for root in roots {
        let Ok(entries)=fs::read_dir(root) else {continue};
        for entry in entries.flatten().take(4096) {
            let path=entry.path();
            if path.extension().and_then(|x|x.to_str())!=Some("app") {continue;}
            // Read bundle metadata using an OS-owned parser. Never launch discovered applications.
            let info=path.join("Contents/Info.plist");
            if fs::metadata(&info).is_ok_and(|m|m.len()>1024*1024){continue;}
            let value=Command::new("/usr/bin/plutil").args(["-convert","json","-o","-"]).arg(&info)
                .output().ok().filter(|o|o.status.success()).and_then(|o|serde_json::from_slice::<serde_json::Value>(&o.stdout).ok()).unwrap_or_default();
            let name=value["CFBundleDisplayName"].as_str().or_else(||value["CFBundleName"].as_str()).unwrap_or_else(||path.file_stem().and_then(|x|x.to_str()).unwrap_or("App")).to_string();
            let bundle=value["CFBundleIdentifier"].as_str().unwrap_or("").to_string();
            let adapter=adapter_for_app(&name,&bundle).map(str::to_owned);
            let text=format!("{name} {bundle}").to_lowercase();
            if adapter.is_some() || ["agent","assistant","cursor","windsurf","antigravity","cline","roo code","chatgpt","gemini"].iter().any(|w|text.contains(w)) {
                out.push(InstalledApplication{name,bundle_id:bundle,path:path.to_string_lossy().into_owned(),adapter_key:adapter});
            }
        }
    }
    out.sort_by(|a,b|a.path.cmp(&b.path));out.dedup_by(|a,b|a.path==b.path);out
}

pub fn installed_applications(force: bool) -> Vec<InstalledApplication> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<(Instant,Vec<InstalledApplication>)>>> = std::sync::OnceLock::new();
    let mut cache=CACHE.get_or_init(Default::default).lock().unwrap();
    if !force {if let Some((at,rows))=&*cache {if at.elapsed()<Duration::from_secs(60){return rows.clone();}}}
    let mut roots=vec![PathBuf::from("/Applications")];
    if let Ok(home)=expand_user_path("~/Applications"){roots.push(home);}
    let rows=inventory_at(&roots);*cache=Some((Instant::now(),rows.clone()));rows
}


fn expand_categories(spec: &AgentRootSpec, out: &mut Vec<AgentRootSpec>) {
    let base=&spec.path;
    let cached=effective_root_cache().lock().unwrap().get(base).filter(|(at,_)|at.elapsed()<Duration::from_secs(60)).map(|(_,paths)|paths.clone());
    if let Some(paths)=cached {
        for path in paths {
            let mut cursor=base.clone();let mut valid=true;
            if let Ok(relative)=path.strip_prefix(base){for part in relative.components(){
                cursor.push(part);if !fs::symlink_metadata(&cursor).is_ok_and(|m|m.is_dir()&&!m.file_type().is_symlink()) || cursor.join("SKILL.md").is_file(){valid=false;break;}
            }}else{valid=false;}
            if valid {let mut child=spec.clone();child.path=path;out.push(child);}
        }return;
    }
    let before=out.len();
    let mut pending=vec![(base.clone(),0usize)];let mut visited=0;
    while let Some((parent,depth))=pending.pop() {
        if depth>=8 || visited>=4096 {continue;}
        let Ok(entries)=fs::read_dir(&parent) else{continue};
        for entry in entries.flatten() {
            visited+=1;
            let p=entry.path();
            let Ok(meta)=fs::symlink_metadata(&p) else{continue};
            if !meta.is_dir() || meta.file_type().is_symlink() || !p.starts_with(base) {continue;}
            if p.join("SKILL.md").is_file(){continue;}
            let Ok(real)=fs::canonicalize(&p) else{continue};
            if real!=p || !real.starts_with(base){continue;}
            let mut child=spec.clone();child.path=p.clone();out.push(child);pending.push((p,depth+1));
        }
    }
    let paths=out[before..].iter().map(|r|r.path.clone()).collect::<Vec<_>>();
    let mut cache=effective_root_cache().lock().unwrap();if cache.len()>=64{cache.clear();}cache.insert(base.clone(),(Instant::now(),paths));

}

pub fn discover(db:&Database)->AppResult<Vec<InstalledApplication>> {
    invalidate_effective_roots();let apps=installed_applications(true);cached_cli_probes(true);agents_list(db,true)?;Ok(apps)
}

type EffectiveRootCache=HashMap<PathBuf,(Instant,Vec<PathBuf>)>;
fn effective_root_cache()->&'static std::sync::Mutex<EffectiveRootCache>{
    static CACHE:std::sync::OnceLock<std::sync::Mutex<EffectiveRootCache>>=std::sync::OnceLock::new();CACHE.get_or_init(Default::default)
}
pub(crate) fn invalidate_effective_roots(){effective_root_cache().lock().unwrap().clear();}

#[cfg(test)]
mod cli_repair_tests{
 use super::*;
 #[test]
 fn stale_or_incomplete_cli_is_not_current_evidence(){
  let old=CliProbe{state:"detected",version:Some("1.0".into()),checked_at:Some(Instant::now()-Duration::from_secs(61))};assert_eq!(old.current().state,"unverified");assert_eq!(old.current().version,old.version);
  let pending=CliProbe{state:"unverified",version:Some("1.0".into()),checked_at:Some(Instant::now())};assert_eq!(pending.current().state,"unverified");
  let unknown=CliProbe::unknown();let old=HashMap::from([("slow".to_string(),CliProbe{state:"unverified",version:None,checked_at:Some(Instant::now())}),("pending".to_string(),unknown)]);let order=std::sync::Mutex::new(Vec::new());
  probe_cli_queue(vec!["slow".into(),"pending".into()],&old,|key,_|{order.lock().unwrap().push(key.to_owned());CliProbe::unknown()});assert_eq!(order.lock().unwrap()[0],"pending");
 }
 #[test]
 fn all_slow_probes_stop_at_budget_without_children(){
  use std::os::unix::fs::PermissionsExt;let t=tempfile::tempdir().unwrap();let path=t.path().join("slow");fs::write(&path,"#!/bin/sh\nexec /bin/sleep 20\n").unwrap();fs::set_permissions(&path,fs::Permissions::from_mode(0o755)).unwrap();
  let start=Instant::now();let rows=probe_cli_queue((0..5).map(|i|format!("slow-{i}")).collect(),&HashMap::new(),|_,deadline|probe_cli_binary(path.as_os_str(),deadline));assert!(start.elapsed()<Duration::from_millis(4500));assert_eq!(rows.len(),5);assert!(rows.values().all(|r|r.state=="unverified"));
  let absent=probe_cli_binary(t.path().join("absent").as_os_str(),Instant::now()+Duration::from_secs(1));assert_eq!(absent.state,"not_found");
 }
}
