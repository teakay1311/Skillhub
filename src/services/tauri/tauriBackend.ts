import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open as dialogOpen, save as dialogSave } from '@tauri-apps/plugin-dialog';
import { openPath, openUrl, revealItemInDir } from '@tauri-apps/plugin-opener';

export interface GitHubConnectionStatus {
  configured: boolean;
  state: string;
  login?: string | null;
  subject?: number | null;
  expires_at?: number | null;
  message?: string | null;
  generation: number;
  quotas?: { resource: string; remaining: number; limit: number; reset_at: number }[];
}
export interface GitHubLoginIntent {
  intentId: string;
  expectedGeneration: number;
}

export interface BackendErrorPayload {
  kind: string;
  code: string;
  title: string;
  message: string;
  field?: string;
  retry_after_secs?: number;
  data?: unknown;
}

export interface GroupDto {
  group_uuid: string;
  name: string;
  sort_order: number;
  is_system: boolean;
  revision: number;
  count: number;
}

export interface SkillSourceDto {
  provider: string;
  repo: string;
  path: string;
  ref: string;
  commit_sha: string;
  rev: string;
  package_hash: string;
  upstream_base_hash: string;
  license: string;
  requirements: string;
  key: string;
}

export interface SkillDto {
  skill_uuid: string;
  display_name: string;
  description: string;
  description_override?: string | null;
  group_uuid: string;
  group_name: string;
  slug: string;
  package_hash: string;
  byte_size: number;
  file_count: number;
  files: string[];
  skill_md: string;
  source?: SkillSourceDto | null;
  revision: number;
  state: 'active' | 'trash';
  installed_agents: string[];
  status: 'ok' | 'update' | 'conflict';
  safety_status: string;
  created_at: string;
  updated_at: string;
}

export interface AgentDto {
  cli_probe_state?:'detected'|'not_found'|'unverified';
  app_detected?: boolean; cli_detected?: boolean; skills_readable?: boolean; install_ready?: boolean; evidence?: string[];
  agent_uuid: string;
  adapter_key: string;
  display_name: string;
  global_root: string;
  is_custom: boolean;
  detected: boolean;
  detected_version?: string | null;
  ready: boolean;
  supports_project: boolean;
  installed_count: number;
}

export interface InstallRecordDto {
  physical_key: string;
  canonical_path: string;
  owner_skill_uuid?: string | null;
  owner_snapshot_name: string;
  agent_uuid: string;
  agent_name: string;
  scope: 'Global' | 'Project';
  project_uuid?: string | null;
  project_path: string;
  ownership: 'managed' | 'adopted' | 'unmanaged' | 'protected';
  presence: 'present' | 'missing' | 'unknown' | 'untracked';
  integrity: 'same' | 'old' | 'modified' | 'unknown';
  safety: 'valid' | 'invalid' | 'sensitive';
  availability: 'available' | 'disabled' | 'shadowed' | 'unknown';
  observed_hash?: string | null;
  status: 'ok' | 'update' | 'conflict';
}

export interface ScanRootDto {
  root_uuid: string;
  agent_uuid: string;
  agent_name: string;
  scope: 'Global' | 'Project';
  project_uuid?: string | null;
  canonical_path: string;
  enabled: boolean;
  permission_state: string;
}

export interface ObservedLocationDto {
  source_paths?: string[];
  physical_key: string;
  path: string;
  agents: string[];
  scope: 'Global' | 'Project';
  project: string;
  location_type: string;
  presence: 'present' | 'missing' | 'unknown' | 'untracked';
  ownership: 'managed' | 'adopted' | 'unmanaged' | 'protected';
  tracked: boolean;
}

export interface ObservedSkillDto {
  content_readable?: boolean;
  content_block_reason?: string | null;
  candidate_id: string;
  slug: string;
  display_name: string;
  description: string;
  content_hash?: string | null;
  skill_md: string;
  files: string[];
  state_code: string;
  status_label: string;
  safety_reasons: string[];
  has_protected: boolean;
  has_writable: boolean;
  matched_skill_uuid?: string | null;
  matched_base_hash?: string | null;
  source?: SkillSourceDto | null;
  locations: ObservedLocationDto[];
}

export interface ScanRunResultDto {
  run_uuid: string;
  scanned_agents: string[];
  include_projects: boolean;
  total_skills: number;
  total_locations: number;
  observations: ObservedSkillDto[];
  errors: { path: string; reason: string }[];
  last_scan_at: string;
  cancelled: boolean;
}

export interface CatalogRepoDto {
  needs_live_index?:boolean;
  repo_id: string;
  repo: string;
  enabled: boolean;
  state: string;
  count: number;
  updated_at?: string | null;
  data_origin?: string | null;
  snapshot_built_at?: string | null;
  last_checked_at?: string | null;
  next_refresh_at?: string | null;
  last_error_code?: string | null;
}

export interface CatalogEntryDto {
  package_hash?: string | null;
  entry_id: string;
  key: string;
  name: string;
  description: string;
  repo: string;
  category: string;
  path: string;
  commit_sha: string;
  rev: string;
  date: string;
  license: string;
  requirements: string;
  risk: 'none' | 'review' | 'blocked';
  files: string[];
  skill_md: string;
  status: string;
  status_note?: string | null;
  local_skill_uuid?: string | null;
}

export interface SyncStatusDto {
  connected: boolean;
  store_uuid?: string | null;
  name: string;
  folder_path: string;
  state: string;
  last_icloud_upload_at?: string | null;
  status: string;
  auto_sync: boolean;
  paused: boolean;
  last_local_commit_at?: string | null;
  device_uuid: string;
  device_name: string;
  dataset_epoch: number;
  remote_skill_count: number;
  remote_bytes?: number | null;
  conflict_backup_count: number;
  pending_conflict?: boolean;
  needs_first_setup: boolean;
  workspace_switched_store: boolean;
}

export interface DeviceProfileRecordDto {
  skill_uuid: string;
  skill_name: string;
  package_hash: string;
  adapter_key: string;
  agent_display_name: string;
  custom_agent_uuid?: string | null;
  scope: 'Global' | 'Project';
  project_uuid?: string | null;
  project_name?: string | null;
}

export interface DeviceProfileDto {
  device_uuid: string;
  display_name: string;
  is_current: boolean;
  records: DeviceProfileRecordDto[];
  updated_at: string;
}

export interface ConflictBackupDto {
  backup_id: string;
  conflict_id: string;
  entity_uuid: string;
  display_name: string;
  storage_scope: 'local' | 'cloud' | 'both';
  context: string;
  created_at: string;
  available_offline: boolean;
}

export interface EditorDraftDto {
  skill_uuid: string;
  base_hash: string;
  base_revision: number;
  draft_text: string;
  dirty: boolean;
  updated_at: string;
}

export interface LogEntryDto {
  log_id: number;
  timestamp: string;
  op_type: string;
  title: string;
  message: string;
}

export interface FileTreeEntryDto {
  rel_path: string;
  is_dir: boolean;
  size: number;
}

export interface FilePreviewDto {
  rel_path: string;
  is_binary: boolean;
  truncated: boolean;
  size: number;
  content: string;
  redacted: boolean;
}

export interface ImportCandidateDto {
  candidate_id: string;
  display_name: string;
  slug: string;
  description: string;
  package_hash?: string | null;
  status: string;
  reason: string;
  conflict_skill_uuid?: string | null;
  conflict_skill_name?: string | null;
  staging_dir: string;
  files: string[];
}

export interface ImportInspectDto {
  staging_id: string;
  source_summary: string;
  candidates: ImportCandidateDto[];
  valid_count: number;
  conflict_count: number;
}

export interface PlanRowDto {
  skill_uuid: string;
  skill_name: string;
  package_hash: string;
  agent_uuid: string;
  agent_name: string;
  scope: 'Global' | 'Project';
  project_path: string;
  physical_key: string;
  target_path: string;
  action: string;
  reason: string;
  chosen_owner_uuid?: string | null;
  chosen_owner_name?: string | null;
  is_shared: boolean;
}

export interface InstallPlanDto {
  plan_id: string;
  rows: PlanRowDto[];
  ready_count: number;
  link_count: number;
  shared_count: number;
  blocked_count: number;
  can_commit: boolean;
}

export interface OperationSummaryDto {
  operation_id: string;
  title: string;
  message: string;
  ok_count: number;
  linked_count: number;
  skipped_count: number;
  error_count: number;
  cancelled: boolean;
  rows: {
    label: string;
    agent: string;
    scope: string;
    target_path: string;
    status: string;
    reason: string;
  }[];
  lines: string[];
}

export interface SyncConflictItemDto {
  cloud_pair?: boolean;
  conflict_id: string;
  skill_uuid: string;
  display_name: string;
  signature: string;
  is_delete_conflict: boolean;
  local_deleted: boolean;
  remote_deleted: boolean;
  local_lines: string[];
  remote_lines: string[];
  total_conflicts: number;
}

export interface SyncNowOutcomeDto {
  status: string;
  message: string;
  revision_id?: string | null;
  uploaded_packages: number;
  downloaded_packages: number;
  conflicts: SyncConflictItemDto[];
  account: SyncStatusDto;
}

export interface EditorCommitResultDto {
  outcome: 'saved' | 'unchanged' | 'conflict';
  skill?: SkillDto;
  reason?: string;
  original_state?: string;
  base_hash?: string;
  current_hash?: string | null;
  has_base_package?: boolean;
}

export interface AppBootstrapDto {
  github_connection?: GitHubConnectionStatus;
  workspace_uuid: string;
  storage_root: string;
  lang: string;
  watch_enabled: boolean;
  groups: GroupDto[];
  skills: SkillDto[];
  trash: SkillDto[];
  agents: AgentDto[];
  installations: InstallRecordDto[];
  scan_roots: ScanRootDto[];
  last_scan?: ScanRunResultDto | null;
  catalog_repos: CatalogRepoDto[];
  catalog_entries: CatalogEntryDto[];
  sync_connection: SyncStatusDto;
  device_profiles: DeviceProfileDto[];
  conflict_backups: ConflictBackupDto[];
  pending_draft?: EditorDraftDto | null;
  logs: LogEntryDto[];
  capabilities: Record<string, boolean>;
}

/**
 * Dual-mode detector: returns true ONLY inside real Tauri desktop runtime AND NOT in `?screen=` parity mode.
 */
export function isTauriProductionMode(): boolean {
  if (typeof window === 'undefined') return false;
  const hasTauri = '__TAURI_INTERNALS__' in window;
  if (!hasTauri) return false;
  try {
    const params = new URLSearchParams(window.location.search);
    if (!import.meta.env.PROD && params.has('screen')) return false;
  } catch {
    // ignore URL parse failure
  }
  return true;
}

export function extractErrorMessage(err: unknown): { title: string; message: string; code?: string; retryAfterSecs?: number } {
  if (err && typeof err === 'object') {
    const e = err as Partial<BackendErrorPayload>;
    if (e.message) {
      return {
        title: e.title || 'Không thể thực hiện',
        message: e.message,
        code: e.code,
        retryAfterSecs: e.retry_after_secs,
      };
    }
  }
  if (err instanceof Error) {
    return { title: 'Không thể thực hiện', message: err.message };
  }
  return { title: 'Không thể thực hiện', message: String(err) };
}

export interface EditorContext {
  workspace_uuid: string;
  storage_root: string;
  session_id: string;
  expected_draft?: EditorDraftDto;
  operation_id?: string;
}
const draftWrites = new Map<string, Promise<unknown>>();
// An arbitrary IPC rejection cannot prove that the native write stopped.
export function isNativeDiscardError(error: unknown): error is BackendErrorPayload {
  if (!error || typeof error !== 'object' || error instanceof Error) return false;
  const value = error as Partial<BackendErrorPayload>;
  return ['validation','conflict','security_blocked','permission_denied','not_found','network_or_quota','revision_mismatch','cancelled','internal'].includes(value.kind ?? '')
    && typeof value.code === 'string' && value.code.length > 0
    && typeof value.title === 'string' && typeof value.message === 'string';
}
export function writeDraft<T>(id: string, fn: () => Promise<T>): Promise<T> {
  const next = (draftWrites.get(id) ?? Promise.resolve()).then(fn, fn);
  draftWrites.set(id, next);
  return next.finally(() => {
    if (draftWrites.get(id) === next) draftWrites.delete(id);
  });
}

export const tauriBackend = {
  // 1. Bootstrap & Settings
  appBootstrap: async () => (await invoke<{data: AppBootstrapDto}>('app_read_state', {request: {sections: [], request_id: 0}})).data,
  appReadState: (sections: string[], requestId: number) => invoke<{workspace_uuid: string; storage_root: string; dataset_generation: number; request_id: number;startup_elapsed_ms?:number; data: Partial<AppBootstrapDto>}>('app_read_state', {request: {sections, request_id: requestId}}),
  scanObservationDetail: (runUuid: string, candidateId: string) => invoke<ObservedSkillDto>('scan_observation_detail', {runUuid, candidateId}),
  marketplaceEntryDetail: (key: string, commit: string,discoverySessionId?:string) => invoke<CatalogEntryDto>('marketplace_entry_detail', {key, commit,discoverySessionId}),
  marketplaceDiscover: (query:string,page=1,sessionId?:string) => invoke<DiscoveryResult>('marketplace_discover',{query,page,sessionId}),
  marketplaceSearchLocal: (query: string) => invoke<string[]>('marketplace_search_local', {query}),
  settingsUpdate: (args: { lang?: string; watchEnabled?: boolean }) =>
    invoke<{ lang: string; watch_enabled: boolean }>('settings_update', args),
  settingsMigrateStorage: (newRoot: string) =>
    invoke<string>('settings_migrate_storage', { newRoot }),
  settingsCreateBackup: (destDir: string) =>
    invoke<{ path: string; manifest_hash: string }>('settings_create_backup', { destDir }),
  settingsRestoreBackup: (backupZipPath: string, mode: 'merge' | 'replace') =>
    invoke<OperationSummaryDto>('settings_restore_backup', { backupZipPath, mode }),
  logsList: (limit?: number) => invoke<LogEntryDto[]>('logs_list', { limit }),
  logsExport: (destPath: string) => invoke<string>('logs_export', { destPath }),

  // 2. Groups, Skills, Files & Editor
  groupSave: (args: { workspaceUuid: string; groupUuid?: string; name: string; expectedRevision?: number; expectedName?: string }) =>
    invoke<GroupDto>('group_save', args),
  groupDelete: (groupUuid: string, expectedName: string, expectedRevision: number, workspaceUuid: string) =>
    invoke<void>('group_delete', { groupUuid, expectedName, expectedRevision, workspaceUuid }),
  skillUpdateMetadata: (args: {
    skillUuid: string;
    displayName: string;
    descriptionOverride?: string;
    groupUuid: string;
    expectedRevision?: number;
  }) => invoke<SkillDto>('skill_update_metadata', args),
  skillsMoveGroup: (skillUuids: string[], groupUuid: string, workspaceUuid: string) =>
    invoke<number>('skills_move_group', { skillUuids, groupUuid, workspaceUuid }),
  skillsTrash: (skillUuids: string[]) => invoke<number>('skills_trash', { skillUuids }),
  skillRestoreTrash: (skillUuid: string) => invoke<SkillDto>('skill_restore_trash', { skillUuid }),
  skillPurgeTrash: (skillUuid: string) => invoke<void>('skill_purge_trash', { skillUuid }),
  skillListFiles: (skillUuid: string, subdir?: string) =>
    invoke<FileTreeEntryDto[]>('skill_list_files', { skillUuid, subdir }),
  skillReadFilePreview: (skillUuid: string, relPath: string) =>
    invoke<FilePreviewDto>('skill_read_file_preview', { skillUuid, relPath }),
  skillPackageFolder: (skillUuid: string) =>
    invoke<string>('skill_package_folder', { skillUuid }),
  editorOpen: (skillUuid: string, context?: EditorContext) =>
    invoke<EditorDraftDto>('editor_open', { skillUuid, ...(context ? {context} : {}) }),
  editorSaveDraft: (skillUuid: string, draftText: string, dirty = true, context?: EditorContext) => {
    const task=()=>invoke<EditorDraftDto>('editor_save_draft', { skillUuid, draftText, dirty, ...(context ? {context} : {}) });
    return context ? task() : writeDraft(skillUuid,task);
  },
  editorDiscardDraft: (skillUuid: string, workspaceUuid?: string, context?: EditorContext) => {
    const task=()=>invoke<void>('editor_discard_draft', { skillUuid, workspaceUuid, ...(context ? {context} : {}) });
    return context ? task() : writeDraft(skillUuid,task);
  },
  editorReadDraft: (skillUuid: string, context: EditorContext) =>
    invoke<{draft:EditorDraftDto|null;skill:SkillDto|null;receipt:EditorCommitResultDto|null}>('editor_read_draft',{skillUuid,context}),
  editorCommit: (args: {
    skillUuid: string;
    draftText: string;
    baseHash: string;
    keepSeparate: boolean;
    context?: EditorContext;
  }) => invoke<EditorCommitResultDto>('editor_commit', args),

  // 3. Import / Export
  importCancel: (stagingId: string, workspaceUuid: string) => invoke<void>('import_cancel', { stagingId, workspaceUuid }),
  importInspect: (paths: string[], workspaceUuid: string) => invoke<ImportInspectDto>('import_inspect', { paths, workspaceUuid }),
  importCommit: (args: {
    workspaceUuid: string;
    stagingId: string;
    groupUuid: string;
    candidates: ImportCandidateDto[];
    decisions: { candidate_id: string; action: string }[];
  }) => invoke<OperationSummaryDto>('import_commit', args),
  exportSkills: (skillUuids: string[], format: 'zip' | 'dir', destPath: string) =>
    invoke<OperationSummaryDto>('export_skills', { skillUuids, format, destPath }),

  // 4. Agents, Scan, Installer
  agentsDiscover: () => invoke<{name:string;bundle_id:string;path:string;adapter_key:string|null}[]>('agents_discover'),
  sourcePreview: (request: SourceRequest) => invoke<SourcePreview>('source_preview',{request}),
  sourceApply: (request: SourceRequest, planId:string) => invoke<{skill_uuid?:string;error_count?:number;message?:string}>('source_apply',{request,planId}),
  agentsList: (probeCli = true) => invoke<AgentDto[]>('agents_list', { probeCli }),
  agentSave: (input: {
    agent_uuid?: string | null;
    display_name: string;
    global_root: string;
    supports_project?: boolean;
    project_subdir?: string | null;
  }, applicationPath?:string) => invoke<AgentDto>('agent_save', { input,applicationPath }),
  agentDelete: (agentUuid: string) => invoke<void>('agent_delete', { agentUuid }),
  scanRootAdd: (path: string, scope: 'Global' | 'Project', agentUuid?: string) =>
    invoke<ScanRootDto[]>('scan_root_add', { path, scope, agentUuid }),
  scanRootRemove: (rootUuid: string) => invoke<void>('scan_root_remove', { rootUuid }),
  scanStart: (options?: { agent_uuids?: string[]; include_projects?: boolean }, opId?: string) =>
    invoke<ScanRunResultDto>('scan_start', { options, opId }),
  scanAdopt: (request: {
    run_uuid: string;
    group_uuid?: string | null;
    // allow_sensitive is retained for compatibility; true is explicitly rejected.
    items: { candidate_id: string; action: string; allow_sensitive?: boolean }[];
  }) => invoke<OperationSummaryDto>('scan_adopt', { request }),
  installPlan: (request: {
    skill_uuids: string[];
    targets: { agent_uuid: string; scope: 'Global' | 'Project'; project_path?: string | null }[];
  }) => invoke<InstallPlanDto>('install_plan', { request }),
  installApply: (request: {
    skill_uuids: string[];
    targets: { agent_uuid: string; scope: 'Global' | 'Project'; project_path?: string | null }[];
    plan_id?: string | null;
  }, opId?: string) => invoke<OperationSummaryDto>('install_apply', { request, opId }),
  updateConflictApply: (request: {
    targets: { physical_key: string; skill_uuid: string; confirm_unmanaged_overwrite: boolean }[];
  }) => invoke<OperationSummaryDto>('update_conflict_apply', { request }),
  uninstallApply: (targets: { physical_key: string; confirm_unmanaged: boolean }[]) =>
    invoke<OperationSummaryDto>('uninstall_apply', { targets }),

  githubConnectionStatus: () => invoke<GitHubConnectionStatus>('github_connection_status'),
  githubConnect: (intent?: GitHubLoginIntent) => invoke<GitHubConnectionStatus>('github_connect', intent ? { ...intent } : undefined),
  githubDisconnect: () => invoke<GitHubConnectionStatus>('github_disconnect'),
  githubCancelConnect: (intent?: GitHubLoginIntent) => invoke<void>('github_cancel_connect', intent ? { ...intent } : undefined),

  // 5. Marketplace
  marketplaceAddRepo: (repoOrUrl: string) =>
    invoke<CatalogRepoDto>('marketplace_add_repo', { repoOrUrl }),
  marketplaceToggleRepo: (repoId: string, enabled: boolean) =>
    invoke<void>('marketplace_toggle_repo', { repoId, enabled }),
  marketplaceRemoveRepo: (repoId: string) =>
    invoke<void>('marketplace_remove_repo', { repoId }),
  marketplaceRefreshIndex: (repoId?: string, mode: 'auto' | 'manual' = 'manual') =>
    invoke<CatalogRepoDto[]>('marketplace_refresh_index', { repoId, mode }),
  marketplaceInspectUrl: (url: string) =>
    invoke<CatalogEntryDto>('marketplace_inspect_url', { url }),
  marketplaceDownload: (request: {
    repo: string;
    path: string;
    commit_sha: string;
    files: string[];
    license?: string;
    requirements?: string;
    group_uuid?: string | null;
    accept_review_risk?: boolean;
    conflict_action?: string | null;
  }) => invoke<SkillDto>('marketplace_download', { request }),
  marketplaceUpdateSkill: (skillUuid: string, expectedCommit: string, expectedHash: string, acceptReviewRisk = false) =>
    invoke<SkillDto>('marketplace_update_skill', { skillUuid, expectedCommit, expectedHash, acceptReviewRisk }),

  // 6. User-selected iCloud folder, sync and restore
  syncFolderCreate: (parentPath: string) => invoke<SyncStatusDto>('sync_folder_create', { parentPath }),
  syncFolderConnect: (folderPath: string) => invoke<SyncStatusDto>('sync_folder_connect', { folderPath }),
  syncFolderDisconnect: () => invoke<SyncStatusDto>('sync_folder_disconnect'),
  syncStatus: () => invoke<SyncStatusDto>('sync_status'),
  syncSetSettings: (args: { autoSync?: boolean; paused?: boolean }) =>
    invoke<SyncStatusDto>('sync_set_settings', args),
  syncProbe: () => invoke<[boolean,number]>('sync_probe'),
  syncFirstSetup: (mode: 'upload_local' | 'download_remote' | 'merge') =>
    invoke<SyncNowOutcomeDto>('sync_first_setup', { mode }),
  syncNow: () => invoke<SyncNowOutcomeDto>('sync_now'),
  syncResolveConflict: (
    choices: { conflict_id: string; signature: string; choice: string }[],
    mode?: 'merge' | 'download_remote' | 'upload_local',
  ) => invoke<SyncNowOutcomeDto>('sync_resolve_conflict', { choices, mode: mode ?? null }),
  syncDeleteCloudData: () => invoke<SyncStatusDto>('sync_delete_cloud_data'),
  syncRestoreConflictBackup: (backupId: string) =>
    invoke<string>('sync_restore_conflict_backup', { backupId }),
  syncDeleteConflictBackup: (backupId: string) =>
    invoke<void>('sync_delete_conflict_backup', { backupId }),
  deviceProfileRename: (deviceUuid: string, newName: string) =>
    invoke<void>('device_profile_rename', { deviceUuid, newName }),
  deviceProfileRemove: (deviceUuid: string) =>
    invoke<void>('device_profile_remove', { deviceUuid }),
  cloudRestorePlan: (request: {
    source_device_uuid: string;
    selected_skill_uuids: string[];
    agent_mappings: Record<string, string>;
    project_mappings: Record<string, string>;
    include_project_scope: boolean;
    selected_agents?: string[];
  }) => invoke<InstallPlanDto>('cloud_restore_plan', { request }),
  cloudRestoreApply: (
    request: {
      source_device_uuid: string;
      selected_skill_uuids: string[];
      agent_mappings: Record<string, string>;
      project_mappings: Record<string, string>;
      include_project_scope: boolean;
      selected_agents?: string[];
    },
    opId: string,
    planId: string,
  ) => invoke<OperationSummaryDto>('cloud_restore_apply', { request, opId, planId }),
  operationCancel: (opId: string) => invoke<boolean>('operation_cancel', { opId }),

  // 7. Native macOS Dialogs, Opener & Event Listeners
  pickImportFiles: (directory = false) =>
    dialogOpen({
      multiple: true,
      directory,
      title: directory ? 'Chọn thư mục Skill' : 'Chọn tệp ZIP hoặc SKILL.md',
      filters: directory
        ? undefined
        : [{ name: 'Skill Package', extensions: ['zip', 'md'] }],
    }),
  pickDirectory: (title: string) =>
    dialogOpen({ directory: true, multiple: false, title }),
  pickBackupFile: () =>
    dialogOpen({
      directory: false,
      multiple: false,
      title: 'Chọn tệp sao lưu (.zip)',
      filters: [{ name: 'Backup Archive', extensions: ['zip'] }],
    }),
  saveZipDialog: (defaultPath: string, title = 'Lưu tệp ZIP') =>
    dialogSave({
      defaultPath,
      title,
      filters: [{ name: 'ZIP Archive', extensions: ['zip'] }],
    }),
  saveLogDialog: (defaultPath = 'skill-manager-logs.tsv') =>
    dialogSave({
      defaultPath,
      title: 'Xuất nhật ký hoạt động',
      filters: [{ name: 'Log File', extensions: ['tsv', 'txt'] }],
    }),
  openExternalUrl: (url: string) => openUrl(url),
  openLocalPath: (path: string) => openPath(path),
  revealInFinder: (path: string) => revealItemInDir(path),

  subscribeEvents: async (handlers: {
    onGitHubChanged?: (status: GitHubConnectionStatus) => void;
    onLibraryChanged?: () => void;
    onSyncChanged?: (acc: SyncStatusDto) => void;
    onExternalChanges?: (ev: { changed_paths: string[]; overflow: boolean; detected_at: string }) => void;
  }): Promise<UnlistenFn[]> => {
    const unlisteners: UnlistenFn[] = [];
    if (handlers.onGitHubChanged) {
      unlisteners.push(await listen<GitHubConnectionStatus>('github-connection-changed', ev => handlers.onGitHubChanged?.(ev.payload)));
    }
    if (handlers.onLibraryChanged) {
      unlisteners.push(await listen('library-changed', () => handlers.onLibraryChanged?.()));
    }
    if (handlers.onSyncChanged) {
      unlisteners.push(
        await listen<SyncStatusDto>('sync-status-changed', (ev) =>
          handlers.onSyncChanged?.(ev.payload),
        ),
      );
    }
    if (handlers.onExternalChanges) {
      unlisteners.push(
        await listen<{ changed_paths: string[]; overflow: boolean; detected_at: string }>(
          'scan-external-changes',
          (ev) => handlers.onExternalChanges?.(ev.payload),
        ),
      );
    }
    return unlisteners;
  },
};

export interface SourceRequest {workspace_uuid:string;physical_key:string;action:'adopt'|'update'|'unlink_alias';source_entry_id?:string;skill_uuid?:string}
export interface SourcePreview {request:SourceRequest;plan_id:string;target:string;old_hash:string;new_hash?:string;owner_skill_uuid?:string;entries:{source_entry_id:string;path:string;agent_uuid:string;agent:string;is_symlink:boolean;read_only:boolean}[];affected_agents:string[];can_adopt:boolean;can_update:boolean;can_unlink:boolean;blocked_reason?:string;selected_agent_still_available:boolean}

export interface DiscoveryResult {session_id:string;entries:CatalogEntryDto[];repos:string[];checked:number;total_repositories:number;page:number;has_next_page:boolean;paused:boolean;incomplete:boolean;errors:string[]}
