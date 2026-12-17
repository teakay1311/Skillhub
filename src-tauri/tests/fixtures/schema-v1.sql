
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;

CREATE TABLE IF NOT EXISTS app_meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS packages (
  package_hash TEXT PRIMARY KEY,
  total_bytes INTEGER NOT NULL,
  file_count INTEGER NOT NULL,
  manifest_json TEXT NOT NULL,
  skill_md_text TEXT NOT NULL,
  slug TEXT NOT NULL,
  yaml_description TEXT NOT NULL,
  validation_status TEXT NOT NULL,
  safety_status TEXT NOT NULL,
  safety_reasons_json TEXT NOT NULL DEFAULT '[]',
  created_at TEXT NOT NULL,
  unreferenced_since TEXT
);

CREATE TABLE IF NOT EXISTS groups (
  group_uuid TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  normalized_name TEXT NOT NULL,
  sort_order INTEGER NOT NULL,
  is_system INTEGER NOT NULL DEFAULT 0,
  revision INTEGER NOT NULL DEFAULT 1,
  updated_at TEXT NOT NULL,
  deleted_at TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_groups_active_norm
  ON groups(normalized_name) WHERE deleted_at IS NULL;

CREATE TABLE IF NOT EXISTS skills (
  skill_uuid TEXT PRIMARY KEY,
  display_name TEXT NOT NULL,
  description_override TEXT,
  group_uuid TEXT NOT NULL REFERENCES groups(group_uuid),
  slug TEXT NOT NULL,
  package_hash TEXT REFERENCES packages(package_hash),
  source_json TEXT,
  revision INTEGER NOT NULL DEFAULT 1,
  state TEXT NOT NULL CHECK(state IN ('active','trash','purged')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  deleted_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_skills_state_group ON skills(state, group_uuid);

CREATE VIRTUAL TABLE IF NOT EXISTS skills_fts USING fts5(
  skill_uuid UNINDEXED,
  display_name,
  description,
  skill_md,
  tokenize = 'unicode61 remove_diacritics 0'
);

CREATE TABLE IF NOT EXISTS agents (
  agent_uuid TEXT PRIMARY KEY,
  adapter_key TEXT NOT NULL,
  display_name TEXT NOT NULL,
  global_root TEXT NOT NULL,
  is_custom INTEGER NOT NULL DEFAULT 0,
  detected INTEGER NOT NULL DEFAULT 0,
  detected_version TEXT,
  ready INTEGER NOT NULL DEFAULT 0,
  capabilities_json TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE IF NOT EXISTS projects (
  project_uuid TEXT PRIMARY KEY,
  display_name TEXT NOT NULL,
  canonical_path TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS scan_roots (
  root_uuid TEXT PRIMARY KEY,
  agent_uuid TEXT NOT NULL REFERENCES agents(agent_uuid),
  scope TEXT NOT NULL CHECK(scope IN ('Global','Project')),
  project_uuid TEXT REFERENCES projects(project_uuid),
  canonical_path TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  permission_state TEXT NOT NULL DEFAULT 'ok',
  UNIQUE(agent_uuid, scope, canonical_path)
);

CREATE TABLE IF NOT EXISTS scan_runs (
  run_uuid TEXT PRIMARY KEY,
  scope_json TEXT NOT NULL,
  started_at TEXT NOT NULL,
  ended_at TEXT,
  counts_json TEXT NOT NULL DEFAULT '{}',
  errors_json TEXT NOT NULL DEFAULT '[]',
  status TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS observations (
  observation_uuid TEXT PRIMARY KEY,
  scan_run_uuid TEXT NOT NULL REFERENCES scan_runs(run_uuid) ON DELETE CASCADE,
  physical_key TEXT NOT NULL,
  root_uuid TEXT,
  canonical_path TEXT NOT NULL,
  content_hash TEXT,
  candidate_slug TEXT NOT NULL,
  display_name TEXT NOT NULL,
  description TEXT NOT NULL,
  presence TEXT NOT NULL,
  safety TEXT NOT NULL,
  ownership TEXT NOT NULL,
  location_type TEXT NOT NULL,
  agents_json TEXT NOT NULL,
  scope TEXT NOT NULL,
  project_path TEXT NOT NULL DEFAULT '',
  source_json TEXT,
  observed_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS physical_installations (
  physical_key TEXT PRIMARY KEY,
  canonical_path TEXT NOT NULL UNIQUE,
  dev_ino TEXT,
  observed_hash TEXT,
  owner_skill_uuid TEXT REFERENCES skills(skill_uuid) ON DELETE SET NULL,
  owner_snapshot_name TEXT NOT NULL DEFAULT '',
  ownership TEXT NOT NULL CHECK(ownership IN ('managed','adopted','unmanaged','protected')),
  presence TEXT NOT NULL,
  integrity TEXT NOT NULL,
  safety TEXT NOT NULL,
  verified_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS agent_consumers (
  physical_key TEXT NOT NULL REFERENCES physical_installations(physical_key) ON DELETE CASCADE,
  agent_uuid TEXT NOT NULL REFERENCES agents(agent_uuid),
  scope TEXT NOT NULL CHECK(scope IN ('Global','Project')),
  project_uuid TEXT REFERENCES projects(project_uuid),
  availability TEXT NOT NULL DEFAULT 'available',
  UNIQUE(physical_key, agent_uuid, scope, project_uuid)
);
DELETE FROM agent_consumers
WHERE rowid NOT IN (
  SELECT MIN(rowid) FROM agent_consumers
  GROUP BY physical_key, agent_uuid, scope, COALESCE(project_uuid, '')
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_agent_consumers_uniq
  ON agent_consumers(physical_key, agent_uuid, scope, COALESCE(project_uuid, ''));

CREATE TABLE IF NOT EXISTS catalog_repos (
  repo_id TEXT PRIMARY KEY,
  canonical_repo TEXT NOT NULL UNIQUE,
  enabled INTEGER NOT NULL DEFAULT 1,
  etag TEXT,
  indexed_commit TEXT,
  entry_count INTEGER NOT NULL DEFAULT 0,
  index_state TEXT NOT NULL DEFAULT 'Chưa lập chỉ mục',
  updated_at TEXT,
  revision INTEGER NOT NULL DEFAULT 1,
  deleted_at TEXT
);

CREATE TABLE IF NOT EXISTS catalog_entries (
  entry_id TEXT PRIMARY KEY,
  repo_id TEXT NOT NULL REFERENCES catalog_repos(repo_id) ON DELETE CASCADE,
  canonical_repo TEXT NOT NULL,
  skill_dir TEXT NOT NULL,
  display_name TEXT NOT NULL,
  description TEXT NOT NULL,
  category TEXT NOT NULL,
  commit_sha TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  license TEXT NOT NULL,
  requirements TEXT NOT NULL DEFAULT '',
  risk TEXT NOT NULL DEFAULT 'none',
  files_json TEXT NOT NULL DEFAULT '[]',
  skill_md_cache TEXT,
  package_hash TEXT,
  UNIQUE(canonical_repo, skill_dir)
);

CREATE TABLE IF NOT EXISTS sync_accounts (
  account_sub TEXT PRIMARY KEY,
  email TEXT NOT NULL,
  display_name TEXT NOT NULL,
  dataset_uuid TEXT NOT NULL,
  dataset_epoch INTEGER NOT NULL DEFAULT 1,
  workspace_binding_uuid TEXT,
  consent_snapshot_hash TEXT,
  enabled INTEGER NOT NULL DEFAULT 0,
  paused INTEGER NOT NULL DEFAULT 1,
  auto_sync INTEGER NOT NULL DEFAULT 1,
  device_uuid TEXT NOT NULL,
  device_name TEXT NOT NULL,
  base_revision_id TEXT,
  base_manifest_json TEXT,
  last_sync_at TEXT,
  dirty_pending INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS sync_device_profiles (
  account_sub TEXT NOT NULL,
  device_uuid TEXT NOT NULL,
  display_name TEXT NOT NULL,
  is_current INTEGER NOT NULL DEFAULT 0,
  records_json TEXT NOT NULL DEFAULT '[]',
  updated_at TEXT NOT NULL,
  deleted_at TEXT,
  PRIMARY KEY(account_sub, device_uuid)
);

CREATE TABLE IF NOT EXISTS conflict_backups (
  backup_id TEXT PRIMARY KEY,
  account_sub TEXT NOT NULL,
  dataset_epoch INTEGER NOT NULL,
  storage_scope TEXT NOT NULL CHECK(storage_scope IN ('local','cloud','both')),
  conflict_id TEXT NOT NULL,
  entity_type TEXT NOT NULL,
  entity_uuid TEXT NOT NULL,
  display_name TEXT NOT NULL,
  package_hash TEXT,
  metadata_snapshot_json TEXT NOT NULL,
  context TEXT NOT NULL,
  remote_file_id TEXT,
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS local_backups (
  backup_id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,
  file_path TEXT NOT NULL,
  manifest_hash TEXT NOT NULL,
  related_entity TEXT,
  pinned_by_journal INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS editor_drafts (
  workspace_uuid TEXT NOT NULL,
  skill_uuid TEXT NOT NULL,
  base_hash TEXT NOT NULL,
  base_revision INTEGER NOT NULL,
  draft_text TEXT NOT NULL,
  dirty INTEGER NOT NULL DEFAULT 1,
  updated_at TEXT NOT NULL,
  PRIMARY KEY(workspace_uuid, skill_uuid)
);

CREATE TABLE IF NOT EXISTS op_journal (
  operation_uuid TEXT PRIMARY KEY,
  op_type TEXT NOT NULL,
  status TEXT NOT NULL,
  staging_path TEXT,
  payload_json TEXT NOT NULL,
  result_json TEXT,
  started_at TEXT NOT NULL,
  ended_at TEXT
);

CREATE TABLE IF NOT EXISTS logs (
  log_id INTEGER PRIMARY KEY AUTOINCREMENT,
  timestamp TEXT NOT NULL,
  op_type TEXT NOT NULL,
  title TEXT NOT NULL,
  message TEXT NOT NULL
);
