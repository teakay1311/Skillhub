import type {
  AgentConfig,
  AppState,
  BackendRuntimeMeta,
  CloudDevice,
  InstallRecord,
  LocationType,
  MarketplaceRepo,
  MarketplaceSkill,
  ModalDraft,
  ObservedSkill,
  SkillItem,
} from '../../types/models';
import { mpVisible } from '../mock/marketplaceService';
import { createInitialAppState } from '../../data/fixtures';
import type { AppBootstrapDto, SkillDto } from './tauriBackend';

// JSON cloning restores Object.prototype. Only a group's own entry is a valid lookup.
export function groupUuidForName(meta: BackendRuntimeMeta | undefined, name: string): string | undefined {
  const ids = meta?.groupUuidByName;
  const id = ids && Object.hasOwn(ids, name) ? ids[name] : undefined;
  if (typeof id === 'string' && id.length > 0) return id;
  return name === 'Chưa phân nhóm' ? '00000000-0000-4000-8000-000000000001' : undefined;
}

// Capture identity once, before a library refresh can reuse the old name.
export function bindGroupDraft(state: AppState, type: string, draft: ModalDraft) {
  const meta = state.backendMeta;
  draft.workspaceUuid = meta?.workspaceUuid;
  if (type === 'group') {
    if (draft.mode === 'edit') {
      draft.originalGroupUuid = groupUuidForName(meta, draft.old);
      draft.expectedGroupRevision = meta?.groupsByUuid[draft.originalGroupUuid]?.revision;
    }
    return;
  }
  draft.selectedGroupUuid = groupUuidForName(meta, draft.group ?? 'Chưa phân nhóm');
  if (type === 'move') {
    draft.skillUuids = (draft.ids ?? []).map((id: number) => meta?.skillUuidById[id]);
  }
}

function stableIdAllocator(prev?: BackendRuntimeMeta) {
  const idBySkillUuid: Record<string, number> = { ...(prev?.idBySkillUuid ?? {}) };
  const skillUuidById: Record<number, string> = {};
  let maxId = 0;
  for (const [uuid, id] of Object.entries(idBySkillUuid)) {
    skillUuidById[id] = uuid;
    if (id > maxId) maxId = id;
  }
  const getOrAssign = (uuid: string): number => {
    if (idBySkillUuid[uuid] !== undefined) return idBySkillUuid[uuid];
    maxId += 1;
    idBySkillUuid[uuid] = maxId;
    skillUuidById[maxId] = uuid;
    return maxId;
  };
  return { getOrAssign, idBySkillUuid, skillUuidById, getNextId: () => maxId + 1 };
}

function mapSkillDto(dto: SkillDto, id: number): SkillItem {
  return {
    id,
    uuid: dto.skill_uuid,
    slug: dto.slug,
    packageHash: dto.package_hash,
    groupUuid: dto.group_uuid,
    safetyStatus: dto.safety_status,
    n: dto.display_name,
    d: dto.description,
    g: dto.group_name,
    a: dto.installed_agents,
    status: dto.status,
    md: dto.skill_md,
    cloudKey: dto.skill_uuid,
    files: dto.files,
    revision: dto.revision,
    source: dto.source
      ? {
          repo: dto.source.repo,
          path: dto.source.path,
          rev: dto.source.rev,
          baseMD: dto.skill_md,
          locallyModified: !dto.source.upstream_base_hash || dto.package_hash !== dto.source.upstream_base_hash,
          key: dto.source.key,
        }
      : undefined,
  };
}

function mapLocationType(raw: string): LocationType {
  if (raw === 'plugin' || raw === 'system' || raw === 'symlink') return raw;
  if (raw === 'enterprise' || raw === 'bundled') return 'system';
  return 'personal';
}

/**
 * Pure translator mapping Rust `AppBootstrapDto` into frontend `AppState` (GAP-22: zero fake seed skills!).
 * Preserves current UI navigation/selection/open editor when refreshing live state.
 */
export function bootstrapDtoToAppState(
  dto: AppBootstrapDto,
  prev?: AppState,
): AppState {
  const base = prev ? { ...prev } : createInitialAppState();
  const alloc = stableIdAllocator(prev?.backendMeta);

  const groupUuidByName: Record<string, string> = Object.create(null);
  const groupsByUuid: BackendRuntimeMeta['groupsByUuid'] = Object.create(null);
  const groups: string[] = [];
  for (const g of dto.groups) {
    groupsByUuid[g.group_uuid] = { name: g.name, revision: g.revision };
    groups.push(g.name);
    groupUuidByName[g.name] = g.group_uuid;
  }
  if (!groups.includes('Chưa phân nhóm')) {
    groups.push('Chưa phân nhóm');
  }

  const items: SkillItem[] = dto.skills.map((s) =>
    mapSkillDto(s, alloc.getOrAssign(s.skill_uuid)),
  );
  const trash: SkillItem[] = dto.trash.map((s) =>
    mapSkillDto(s, alloc.getOrAssign(s.skill_uuid)),
  );

  if (dto.pending_draft?.dirty) alloc.getOrAssign(dto.pending_draft.skill_uuid);
  const agentUuidByName: Record<string, string> = {};
  const agents: AgentConfig[] = dto.agents.map((a) => {
    agentUuidByName[a.display_name] = a.agent_uuid;
    return {
      n: a.display_name,
      path: a.global_root,
      found: a.detected || a.ready,
      uuid: a.agent_uuid,
      adapterKey: a.adapter_key,
      isCustom: a.is_custom,
      version: a.detected_version,
      supportsProject: a.supports_project,
    };
  });

  const skillDescByUuid = new Map<string, string>();
  for (const s of dto.skills) skillDescByUuid.set(s.skill_uuid, s.description);

  const inst: InstallRecord[] = dto.installations.map((rec) => {
    const mappedId = rec.owner_skill_uuid ? alloc.getOrAssign(rec.owner_skill_uuid) : -1;
    return {
      id: mappedId,
      agent: rec.agent_name,
      scope: rec.scope,
      project: rec.project_path,
      status: rec.status,
      name: rec.owner_snapshot_name,
      desc:
        (rec.owner_skill_uuid && skillDescByUuid.get(rec.owner_skill_uuid)) ||
        (rec.owner_skill_uuid === null
          ? 'Đã xóa khỏi Thư viện (bản cài mồ côi — có thể gỡ an toàn)'
          : ''),
      observed: rec.ownership === 'unmanaged',
      physical: rec.canonical_path,
      physicalKey: rec.physical_key,
      observationState: rec.presence,
      ownership: rec.ownership,
      integrity: rec.integrity,
      availability: rec.availability,
      ownerSkillUuid: rec.owner_skill_uuid ?? null,
      agentUuid: rec.agent_uuid,
    };
  });

  const mpRepos: MarketplaceRepo[] = dto.catalog_repos.map((r) => ({
    repo: r.repo,
    enabled: r.enabled,
    state: r.state,
    count: r.count,
    repoId: r.repo_id,
    dataOrigin: r.data_origin,
    snapshotBuiltAt: r.snapshot_built_at,
    lastCheckedAt: r.last_checked_at,
    nextRefreshAt: r.next_refresh_at,
    lastErrorCode: r.last_error_code,
  }));

  const mpCatalog: MarketplaceSkill[] = dto.catalog_entries.map((e) => ({
    key: e.key,
    entryId: e.entry_id,
    packageHash: e.package_hash,
    commitSha: e.commit_sha,
    n: e.name,
    d: e.description,
    repo: e.repo,
    g: e.category,
    path: e.path,
    date: e.date,
    license: e.license,
    req: e.requirements,
    rev: e.rev,
    md: e.skill_md,
    files: e.files,
    risk: e.risk,
    backendStatus: e.status,
    statusNote: e.status_note ?? null,
    localSkillUuid: e.local_skill_uuid ?? null,
  }));

  const observed: ObservedSkill[] = (dto.last_scan?.observations ?? []).map((o) => ({
    key: o.candidate_id,
    matchedSkillUuid: o.matched_skill_uuid,
    contentReadable: o.content_readable ?? false,
    contentBlockReason: o.content_block_reason,
    packageHash: o.content_hash,
    n: o.display_name,
    d: o.description,
    md: o.content_readable === true ? o.skill_md : '',
    files: o.content_readable === true ? o.files : [],
    invalid: o.state_code === 'invalid',
    sensitive: o.state_code === 'sensitive',
    backendStateCode: o.state_code as ObservedSkill['backendStateCode'],
    hasProtected: o.has_protected,
    hasWritable: o.has_writable,
    locations: o.locations.map((l) => ({
      path: l.path,
      sourcePaths: l.source_paths ?? [],
      agents: l.agents,
      scope: l.scope,
      project: l.project,
      type: mapLocationType(l.location_type),
      state: l.presence === 'missing' ? 'missing' : l.presence === 'unknown' ? 'unknown' : 'present',
      tracked: l.tracked,
    })),
  }));

  const devices: CloudDevice[] = dto.device_profiles.map((dp) => ({
    id: dp.device_uuid,
    name: dp.display_name,
    records: dp.records.map((r) => ({
      key: r.skill_uuid,
      name: r.skill_name,
      agent:
        agents.find((a) => !a.isCustom && a.adapterKey === r.adapter_key)?.n ??
        r.agent_display_name,
      scope: r.scope,
      project: r.project_name ?? undefined,
      projectId: r.project_uuid ?? undefined,
      adapterKey: r.adapter_key,
      customAgentUuid: r.custom_agent_uuid ?? null,
    })),
  }));

  const activeDetail =
    prev?.detail && items.some((it) => it.id === prev.detail) ? prev.detail : null;
  const groupId = prev && groupUuidForName(prev.backendMeta, prev.group);
  const agentId = prev?.agent && prev.backendMeta?.agentUuidByName[prev.agent];
  const activeGroup = groupId
    ? (dto.groups.find((g) => g.group_uuid === groupId)?.name ?? 'Tất cả')
    : prev && groups.includes(prev.group)
      ? prev.group
      : 'Tất cả';

  const backendMeta: BackendRuntimeMeta = {
    workspaceUuid: dto.workspace_uuid,
    groupUuidByName,
    groupsByUuid,
    skillUuidById: alloc.skillUuidById,
    idBySkillUuid: alloc.idBySkillUuid,
    agentUuidByName,
    lastScanRunUuid: dto.last_scan?.run_uuid,
    capabilities: dto.capabilities,
    pendingDraft: dto.pending_draft
      ? {
          skillUuid: dto.pending_draft.skill_uuid,
          baseHash: dto.pending_draft.base_hash,
          baseRevision: dto.pending_draft.base_revision,
          draftText: dto.pending_draft.draft_text,
          dirty: dto.pending_draft.dirty,
          updatedAt: dto.pending_draft.updated_at,
        }
      : null,
  };

  const next: AppState = {
    ...base,
    productionMode: true,
    backendMeta,
    page: prev?.page ?? 'library',
    group: activeGroup,
    agent: agentId ? (agents.find((a) => a.uuid === agentId)?.n ?? base.agent) : base.agent,
    groups,
    items,
    trash,
    agents,
    inst,
    detail: activeDetail,
    selected: (prev?.selected ?? []).filter((id) => items.some((it) => it.id === id)),
    lang: 'Tiếng Việt',
    library: dto.storage_root,
    nextId: alloc.getNextId(),
    logs: dto.logs.map((l) => ({
      title: l.title,
      msg: `${l.message} (${l.timestamp.slice(0, 19).replace('T', ' ')})`,
    })),
    mp: {
      ...base.mp,
      repos: mpRepos,
      catalog: mpCatalog,
      refreshing: prev?.backendMeta?.workspaceUuid === dto.workspace_uuid && prev?.library === dto.storage_root ? base.mp.refreshing : false,
      connection: mpRepos.some(r => r.enabled && r.lastErrorCode === 'RATE_LIMITED') ? 'rate'
        : mpRepos.some(r => r.enabled && r.lastErrorCode === 'GITHUB_OFFLINE') ? 'offline'
        : mpRepos.some(r => r.enabled && r.lastErrorCode) ? 'error'
        : mpRepos.some(r => r.dataOrigin || r.lastCheckedAt) ? 'ready' : base.mp.connection,
      refreshed: dto.catalog_entries.length > 0 || base.mp.refreshed,
    },
    scan: {
      ...base.scan,
      observed,
      last: dto.last_scan?.last_scan_at
        ? dto.last_scan.last_scan_at.slice(0, 19).replace('T', ' ')
        : '',
      roots: dto.scan_roots.map((r) => ({
        id: r.root_uuid,
        path: r.canonical_path,
        agent: r.agent_name,
        scope: r.scope,
      })),
      watch: dto.watch_enabled,
      first: !dto.last_scan,
      errors: dto.last_scan?.errors ?? [],
      scope: dto.last_scan
        ? {
            agents: dto.last_scan.scanned_agents,
            projects: dto.last_scan.include_projects,
          }
        : undefined,
      latestPaths: undefined,
    },
    cloud: {
      ...base.cloud,
      backendStatus: dto.sync_connection.status,
      connectionState: dto.sync_connection.state,
      lastIcloudUpload: dto.sync_connection.last_icloud_upload_at,
      connected: dto.sync_connection.connected,
      known: dto.sync_connection.remote_skill_count > 0,
      account: {
        name: dto.sync_connection.name,
        folderPath: dto.sync_connection.folder_path,
      },
      auto: dto.sync_connection.auto_sync,
      paused: dto.sync_connection.paused,
      last: dto.sync_connection.last_local_commit_at
        ? dto.sync_connection.last_local_commit_at.slice(0, 19).replace('T', ' ')
        : 'Chưa đồng bộ',
      device: dto.sync_connection.device_name,
      storeUuid: dto.sync_connection.store_uuid ?? null,
      deviceUuid: dto.sync_connection.device_uuid,
      datasetEpoch: dto.sync_connection.dataset_epoch,
      needsFirstSetup: dto.sync_connection.needs_first_setup,
      workspaceSwitchedStore: dto.sync_connection.workspace_switched_store,
      remoteSkillCount: dto.sync_connection.remote_skill_count,
      conflictBackupCount: dto.sync_connection.conflict_backup_count,
      conflict: dto.sync_connection.pending_conflict ?? false,
      remote: dto.sync_connection.connected
        ? {
            items,
            groups,
            repos: mpRepos,
            devices,
          }
        : null,
      conflictBackups: dto.conflict_backups.map((b) => ({
        key: b.backup_id,
        availableOffline: b.available_offline,
        local: null,
        remote: {
          id: -1,
          uuid: b.entity_uuid,
          n: b.display_name,
          d: b.context,
          g: 'Chưa phân nhóm',
          a: [],
          status: 'ok',
          md: '',
        },
        choice: 'remote',
      })),
    },
  };
  if (next.modal === 'cloudFirst' && prev &&
      (!dto.sync_connection.connected || prev.cloud.storeUuid !== next.cloud.storeUuid)) {
    next.modal = null;
    next.draft = {};
  }
  if (next.mp.selected && !mpVisible(next).some((item) => item.key === next.mp.selected)) {
    next.mp.selected = null;
  }
  return next;
}

/**
 * Shared payload builder ensuring 100% consistency between `cloudRestorePlan` (Preview)
 * and `cloudRestoreApply` (Commit), including `selected_agents`, `agent_mappings`, and `project_mappings`.
 */
export function buildCloudRestoreRequest(s: AppState, d: ModalDraft) {
  const agentMappings: Record<string, string> = {};
  for (const ag of s.agents) {
    if (ag.adapterKey && ag.uuid && !ag.isCustom) {
      agentMappings[ag.adapterKey] = ag.uuid;
    }
  }
  if (d.agentMappings && typeof d.agentMappings === 'object') {
    for (const [k, v] of Object.entries(d.agentMappings as Record<string, string>)) {
      if (v && String(v).trim()) agentMappings[k] = String(v).trim();
    }
  }
  const projectMappings: Record<string, string> = {};
  if (d.projects && typeof d.projects === 'object') {
    for (const [k, v] of Object.entries(d.projects as Record<string, string>)) {
      if (v && String(v).trim()) projectMappings[k] = String(v).trim();
    }
  }
  const selectedAgentNames: string[] = Array.isArray(d.agents) ? d.agents.map(String) : [];
  const selectedAgents = selectedAgentNames
    .map((name) => s.agents.find((ag) => ag.n === name)?.uuid)
    .filter((u): u is string => Boolean(u));

  return {
    source_device_uuid: String(d.device || ''),
    selected_skill_uuids: Array.isArray(d.keys) ? d.keys.map(String) : [],
    agent_mappings: agentMappings,
    project_mappings: projectMappings,
    include_project_scope: Object.keys(projectMappings).length > 0,
    selected_agents: selectedAgents,
  };
}
