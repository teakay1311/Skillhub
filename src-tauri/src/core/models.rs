use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const UNGROUPED_UUID: &str = "00000000-0000-4000-8000-000000000001";
pub const UNGROUPED_NAME: &str = "Chưa phân nhóm";

pub const MAX_PACKAGE_BYTES: u64 = 100 * 1024 * 1024; // 100 MiB (§16.1)
pub const MAX_PACKAGE_FILES: usize = 5_000;           // 5,000 files (§16.1)
pub const MAX_PACKAGE_DEPTH: usize = 32;              // 32 levels (§16.1)
pub const MAX_SKILL_MD_BYTES: u64 = 1024 * 1024;      // 1 MiB (§16.1)
pub const MAX_PREVIEW_BYTES: u64 = 1024 * 1024;       // 1 MiB (§16.1)
pub const MAX_BATCH_SKILLS: usize = 500;              // 500 skills (§16.1)
pub const MAX_BATCH_TARGETS: usize = 2_000;           // 2,000 targets (§16.1)
pub const MAX_BACKUP_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB (§16.1)
pub const MAX_BACKUP_FILES: usize = 100_000;          // 100,000 files (§16.1)
pub const DISK_HEADROOM_BYTES: u64 = 256 * 1024 * 1024; // 256 MiB (§16.1)
pub const MAX_LOG_BYTES: u64 = 10 * 1024 * 1024;      // 10 MiB (§17.4)
pub const LOG_RETENTION_DAYS: i64 = 30;               // 30 days (§17.4)

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackageManifestEntry {
    pub path: String,
    pub entry_type: String, // "file"
    pub size: u64,
    pub sha256: String,
    pub executable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageManifest {
    pub version: u32,
    pub entries: Vec<PackageManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillSource {
    pub provider: String, // "GitHub"
    pub repo: String,
    pub path: String,
    #[serde(default)]
    pub r#ref: String,
    pub commit_sha: String,
    pub rev: String,
    #[serde(default)]
    pub package_hash: String,
    pub upstream_base_hash: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub requirements: String,
    pub key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupDto {
    pub group_uuid: String,
    pub name: String,
    pub sort_order: i64,
    pub is_system: bool,
    pub revision: i64,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillDto {
    pub skill_uuid: String,
    pub display_name: String,
    pub description: String,
    pub description_override: Option<String>,
    pub group_uuid: String,
    pub group_name: String,
    pub slug: String,
    pub package_hash: String,
    pub byte_size: u64,
    pub file_count: usize,
    pub files: Vec<String>,
    pub skill_md: String,
    pub source: Option<SkillSource>,
    pub revision: i64,
    pub state: String, // active | trash
    pub installed_agents: Vec<String>,
    pub status: String, // ok | update | conflict
    pub safety_status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentDto {
    #[serde(default)] pub cli_probe_state: String,
    #[serde(default)] pub app_detected: bool,
    #[serde(default)] pub cli_detected: bool,
    #[serde(default)] pub skills_readable: bool,
    #[serde(default)] pub install_ready: bool,
    #[serde(default)] pub evidence: Vec<String>,
    pub agent_uuid: String,
    pub adapter_key: String,
    pub display_name: String,
    pub global_root: String,
    pub is_custom: bool,
    pub detected: bool,
    pub detected_version: Option<String>,
    pub ready: bool,
    pub supports_project: bool,
    pub installed_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallRecordDto {
    pub physical_key: String,
    pub canonical_path: String,
    pub owner_skill_uuid: Option<String>,
    pub owner_snapshot_name: String,
    pub agent_uuid: String,
    pub agent_name: String,
    pub scope: String, // Global | Project
    pub project_uuid: Option<String>,
    pub project_path: String,
    pub ownership: String,   // managed | adopted | unmanaged | protected
    pub presence: String,    // present | missing | unknown | untracked
    pub integrity: String,   // same | old | modified | unknown
    pub safety: String,      // valid | invalid | sensitive
    pub availability: String, // available | disabled | shadowed | unknown
    pub observed_hash: Option<String>,
    pub status: String, // ok | update | conflict
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanRootDto {
    pub root_uuid: String,
    pub agent_uuid: String,
    pub agent_name: String,
    pub scope: String,
    pub project_uuid: Option<String>,
    pub canonical_path: String,
    pub enabled: bool,
    pub permission_state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanErrorDto {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservedLocationDto {
    pub physical_key: String,
    pub path: String,
    pub agents: Vec<String>,
    pub scope: String,
    pub project: String,
    pub location_type: String, // personal | plugin | system | symlink | enterprise | bundled
    pub presence: String,      // present | missing | unknown | untracked
    pub ownership: String,     // managed | adopted | unmanaged | protected
    pub tracked: bool,
    #[serde(default)]
    pub source_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservedSkillDto {
    pub candidate_id: String,
    pub slug: String,
    pub display_name: String,
    pub description: String,
    pub content_hash: Option<String>,
    pub skill_md: String,
    pub files: Vec<String>,
    pub state_code: String, // new | matched | conflict | readonly | invalid | sensitive | missing | unknown
    pub status_label: String,
    pub safety_reasons: Vec<String>,
    pub has_protected: bool,
    pub has_writable: bool,
    pub matched_skill_uuid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_base_hash: Option<String>,
    pub source: Option<SkillSource>,
    pub locations: Vec<ObservedLocationDto>,
    #[serde(default)]
    pub content_readable: bool,
    #[serde(default)]
    pub content_block_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanRunResultDto {
    pub run_uuid: String,
    pub scanned_agents: Vec<String>,
    pub include_projects: bool,
    pub total_skills: usize,
    pub total_locations: usize,
    pub observations: Vec<ObservedSkillDto>,
    pub errors: Vec<ScanErrorDto>,
    pub last_scan_at: String,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanRowDto {
    pub skill_uuid: String,
    pub skill_name: String,
    pub package_hash: String,
    pub agent_uuid: String,
    pub agent_name: String,
    pub scope: String,
    pub project_path: String,
    pub physical_key: String,
    pub target_path: String,
    pub action: String, // install | link | skip | blocked_update | blocked_conflict | blocked_protected | blocked_invalid
    pub reason: String,
    pub chosen_owner_uuid: Option<String>,
    pub chosen_owner_name: Option<String>,
    pub is_shared: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallPlanDto {
    pub plan_id: String,
    pub rows: Vec<PlanRowDto>,
    pub ready_count: usize,
    pub link_count: usize,
    pub shared_count: usize,
    pub blocked_count: usize,
    pub can_commit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationRowResult {
    pub label: String,
    pub agent: String,
    pub scope: String,
    pub target_path: String,
    pub status: String, // installed | linked | updated | removed | skipped | error | cancelled
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationSummaryDto {
    pub operation_id: String,
    pub title: String,
    pub message: String,
    pub ok_count: usize,
    pub linked_count: usize,
    pub skipped_count: usize,
    pub error_count: usize,
    pub cancelled: bool,
    pub rows: Vec<OperationRowResult>,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportCandidateDto {
    pub candidate_id: String,
    pub display_name: String,
    pub slug: String,
    pub description: String,
    pub package_hash: Option<String>,
    pub status: String, // valid | exact_duplicate | trash_match | conflict | invalid | sensitive
    pub reason: String,
    pub conflict_skill_uuid: Option<String>,
    pub conflict_skill_name: Option<String>,
    pub staging_dir: String,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportInspectDto {
    pub staging_id: String,
    pub source_summary: String,
    pub candidates: Vec<ImportCandidateDto>,
    pub valid_count: usize,
    pub conflict_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogRepoDto {
    #[serde(default)] pub needs_live_index: bool,
    pub repo_id: String,
    pub repo: String,
    pub enabled: bool,
    pub state: String,
    pub count: usize,
    pub updated_at: Option<String>,
    #[serde(default)]
    pub data_origin: Option<String>,
    #[serde(default)]
    pub snapshot_built_at: Option<String>,
    #[serde(default)]
    pub last_checked_at: Option<String>,
    #[serde(default)]
    pub next_refresh_at: Option<String>,
    #[serde(default)]
    pub last_error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogEntryDto {
    pub package_hash: Option<String>,
    pub entry_id: String,
    pub key: String,
    pub name: String,
    pub description: String,
    pub repo: String,
    pub category: String,
    pub path: String,
    pub commit_sha: String,
    pub rev: String,
    pub date: String,
    pub license: String,
    pub requirements: String,
    pub risk: String, // none | review | blocked
    pub files: Vec<String>,
    pub skill_md: String,
    pub status: String, // Chưa tải | Đã tải | Có cập nhật | Trong thùng rác | Có trên máy | Bị chặn
    pub status_note: Option<String>,
    pub local_skill_uuid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncStatusDto {
    pub connected: bool,
    pub store_uuid: Option<String>,
    pub name: String,
    pub folder_path: String,
    pub state: String,
    pub last_icloud_upload_at: Option<String>,
    pub status: String,
    pub auto_sync: bool,
    pub paused: bool,
    pub last_local_commit_at: Option<String>,
    pub device_uuid: String,
    pub device_name: String,
    pub dataset_epoch: i64,
    pub remote_skill_count: usize,
    pub remote_bytes: Option<u64>,
    pub conflict_backup_count: usize,
    #[serde(default)]
    pub pending_conflict: bool,
    pub needs_first_setup: bool,
    pub workspace_switched_store: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceProfileRecordDto {
    pub skill_uuid: String,
    pub skill_name: String,
    pub package_hash: String,
    pub adapter_key: String,
    pub agent_display_name: String,
    pub custom_agent_uuid: Option<String>,
    pub scope: String,
    pub project_uuid: Option<String>,
    pub project_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceProfileDto {
    pub device_uuid: String,
    pub display_name: String,
    pub is_current: bool,
    pub records: Vec<DeviceProfileRecordDto>,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictBackupDto {
    pub backup_id: String,
    pub conflict_id: String,
    pub entity_uuid: String,
    pub display_name: String,
    pub storage_scope: String, // local | cloud | both
    pub context: String,
    pub created_at: String,
    pub available_offline: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConflictItemDto {
    #[serde(default)]
    pub cloud_pair: bool,
    pub conflict_id: String,
    pub skill_uuid: String,
    pub display_name: String,
    pub signature: String,
    pub is_delete_conflict: bool,
    pub local_deleted: bool,
    pub remote_deleted: bool,
    pub local_lines: Vec<String>,
    pub remote_lines: Vec<String>,
    pub total_conflicts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditorDraftDto {
    pub skill_uuid: String,
    pub base_hash: String,
    pub base_revision: i64,
    pub draft_text: String,
    pub dirty: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntryDto {
    pub log_id: i64,
    pub timestamp: String,
    pub op_type: String,
    pub title: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileTreeEntryDto {
    pub rel_path: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilePreviewDto {
    pub rel_path: String,
    pub is_binary: bool,
    pub truncated: bool,
    pub size: u64,
    pub content: String,
    pub redacted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationProgressEvent {
    pub op_id: String,
    pub title: String,
    pub message: String,
    pub percent: Option<u8>,
    pub completed: usize,
    pub total: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppBootstrapDto {
    #[serde(default)]
    pub github_connection: crate::services::github_auth::Status,
    pub workspace_uuid: String,
    pub storage_root: String,
    pub lang: String,
    pub watch_enabled: bool,
    pub groups: Vec<GroupDto>,
    pub skills: Vec<SkillDto>,
    pub trash: Vec<SkillDto>,
    pub agents: Vec<AgentDto>,
    pub installations: Vec<InstallRecordDto>,
    pub scan_roots: Vec<ScanRootDto>,
    pub last_scan: Option<ScanRunResultDto>,
    pub catalog_repos: Vec<CatalogRepoDto>,
    pub catalog_entries: Vec<CatalogEntryDto>,
    pub sync_connection: SyncStatusDto,
    pub device_profiles: Vec<DeviceProfileDto>,
    pub conflict_backups: Vec<ConflictBackupDto>,
    pub pending_draft: Option<EditorDraftDto>,
    pub logs: Vec<LogEntryDto>,
    pub capabilities: BTreeMap<String, bool>,
}
