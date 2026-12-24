import { marketplaceConnection } from './marketplaceConnection';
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
import { mpGet, mpVisible } from '../mock/marketplaceService';
import { createInitialAppState } from '../../data/fixtures';
import type { AppBootstrapDto, CatalogEntryDto, SkillDto } from './tauriBackend';

export function marketplaceDetailOwner(state: AppState, item: MarketplaceSkill): string {
  const discovery = item.entryId?.startsWith('discovery:') === true;
  return JSON.stringify([state.backendMeta?.workspaceUuid, state.library, state.githubConnection?.generation,
    discovery ? 'discovery' : 'catalog', discovery ? state.mp.discoverySessionId : null, item.key, item.commitSha]);
}

export function marketplaceDetailLoad(state: AppState, item: MarketplaceSkill) {
  const load = state.mp.detailLoad;
  const current = mpGet(state, state.mp.selected);
  if (!current || marketplaceDetailOwner(state, current) !== marketplaceDetailOwner(state, item)) return;
  return load?.owner === marketplaceDetailOwner(state, item) ? load : undefined;
}

export function agentUuidForName(meta: BackendRuntimeMeta | undefined, name: string): string | undefined {
  const ids = meta?.agentUuidByName;
  const id = ids && Object.hasOwn(ids, name) ? ids[name] : undefined;
  return typeof id === 'string' && id.length > 0 ? id : undefined;
}

// Resolve every selected name against the current Agent list; never silently widen a scan.
export function selectedAgentUuids(state: AppState, names: string[]): string[] | undefined {
  const ids: string[] = [];
  for (const name of names) {
    const id = agentUuidForName(state.backendMeta, name);
    if (!id || !state.agents.some(a => a.n === name && a.uuid === id)) return undefined;
    ids.push(id);
  }
  return ids;
}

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
          commitSha:dto.source.commit_sha,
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
  if (prev && (prev.backendMeta?.workspaceUuid !== dto.workspace_uuid || prev.library !== dto.storage_root)) {
    prev = {...prev, mp: {...prev.mp, catalog: [], discovery:[], discoveryActive:false,discoveryQuery:undefined,discoverySessionId:undefined}, scan: {...prev.scan, observed: []}};
  }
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
  const agentUuidByName: Record<string, string> = Object.create(null);
  const agents: AgentConfig[] = dto.agents.map((a) => {
    agentUuidByName[a.display_name] = a.agent_uuid;
    return {
      n: a.display_name,
      path: a.global_root,
      found: a.detected,
      cliProbeState:a.cli_probe_state,appDetected:a.app_detected,cliDetected:a.cli_detected,skillsReadable:a.skills_readable??a.detected,installReady:a.install_ready??a.ready,evidence:a.evidence,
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
    needsLiveIndex:r.needs_live_index,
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
    md: dto.capabilities.summary_payload ? (prev?.mp.catalog.find(p => p.key === e.key && p.commitSha === e.commit_sha && p.contentLoaded)?.md ?? '') : e.skill_md,
    files: dto.capabilities.summary_payload ? (prev?.mp.catalog.find(p => p.key === e.key && p.commitSha === e.commit_sha && p.contentLoaded)?.files ?? []) : e.files,
    contentLoaded: !dto.capabilities.summary_payload || Boolean(prev?.mp.catalog.some(p => p.key === e.key && p.commitSha === e.commit_sha && p.contentLoaded)),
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
    md: o.content_readable === true ? (dto.capabilities.summary_payload ? (prev?.scan.observed.find(p => p.key === o.candidate_id && p.packageHash === o.content_hash && p.contentLoaded)?.md ?? '') : o.skill_md) : '',
    files: o.content_readable === true ? (dto.capabilities.summary_payload ? (prev?.scan.observed.find(p => p.key === o.candidate_id && p.packageHash === o.content_hash && p.contentLoaded)?.files ?? []) : o.files) : [],
    contentLoaded: !dto.capabilities.summary_payload || Boolean(o.content_readable && prev?.scan.observed.some(p => p.key === o.candidate_id && p.packageHash === o.content_hash && p.contentLoaded)),
    invalid: o.state_code === 'invalid',
    sensitive: o.state_code === 'sensitive',
    backendStateCode: o.state_code as ObservedSkill['backendStateCode'],
    hasProtected: o.has_protected,
    hasWritable: o.has_writable,
    locations: o.locations.map((l) => ({
      path: l.path,
      sourcePaths: l.source_paths ?? [],
      physicalKey:l.physical_key,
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
  const agentId = prev?.agent && agentUuidForName(prev.backendMeta, prev.agent);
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
    githubConnection: dto.github_connection ?? prev?.githubConnection,
    lang: 'Tiếng Việt',
    library: dto.storage_root,
    nextId: alloc.getNextId(),
    logs: dto.logs.map((l) => ({
      title: l.title,
      msg: `${l.message} (${l.timestamp.slice(0, 19).replace('T', ' ')})`,
    })),
    mp: {
      ...base.mp,
      networkError: prev?.backendMeta?.workspaceUuid === dto.workspace_uuid && prev?.library === dto.storage_root && prev?.githubConnection?.generation === dto.github_connection?.generation ? base.mp.networkError : undefined,
      repos: mpRepos,
      catalog: mpCatalog,
      refreshing: prev?.backendMeta?.workspaceUuid === dto.workspace_uuid && prev?.library === dto.storage_root ? base.mp.refreshing : false,
      connection: marketplaceConnection(mpRepos),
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
  const selectedEntry = mpGet(next, next.mp.selected);
  if (next.mp.selected && !mpVisible(next).some((item) => item.key === next.mp.selected) &&
      !(next.mp.discoveryActive && selectedEntry && !selectedEntry.entryId?.startsWith('discovery:'))) {
    next.mp.selected = null;
  }
  const load = prev?.mp.detailLoad;
  const oldItem = prev && mpGet(prev, prev.mp.selected);
  const nextItem = mpGet(next, next.mp.selected);
  next.mp.detailLoad = undefined;
  if (load && prev && oldItem && nextItem && oldItem.key === nextItem.key && nextItem.contentLoaded === false &&
      marketplaceDetailLoad(prev, oldItem) === load &&
      marketplaceDetailOwner(next, { ...nextItem, commitSha: oldItem.commitSha }) === load.owner) {
    // Readback replaces row objects; a new revision ends the old view without silently fetching again.
    next.mp.detailLoad = oldItem.commitSha === nextItem.commitSha ? load : {
      owner: marketplaceDetailOwner(next, nextItem), token: load.token, status: 'error',
      message: 'Phiên bản danh mục đã thay đổi. Đóng và mở lại chi tiết để tải phiên bản hiện tại.',
    };
  }
  if(mpRepos.some(r=>r.state==='Đã lưu cấu hình, chưa nạp được danh mục.'&&!prev?.mp.repos.some(old=>old.repo===r.repo&&old.state===r.state)))next.toast='Đã lưu cấu hình, chưa nạp được danh mục.';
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

/** Empty means full snapshot; a full request must dominate queued partial reads. */
export function mergeReadSections(current:readonly string[],incoming:readonly string[]):string[]{
  return current.length&&incoming.length?[...new Set([...current,...incoming])]:[];
}

/** Apply one pinned body; result rows never own all previously opened discovery bodies. */
export function applyMarketplaceDetail(
  state:AppState, item:MarketplaceSkill, detail:CatalogEntryDto,
  owner:{workspace?:string;root:string;session?:string;authGeneration?:number},
):MarketplaceSkill {
  const discovery=item.entryId?.startsWith('discovery:')===true;
  const cancelled=()=>({code:'CANCELLED',message:'Phiên bản danh mục hoặc thư viện đã thay đổi.'});
  if(owner.authGeneration!==state.githubConnection?.generation)throw cancelled();
  if(state.backendMeta?.workspaceUuid!==owner.workspace||state.library!==owner.root||item.key!==detail.key||item.commitSha!==detail.commit_sha)throw cancelled();
  const mp=state.mp;
  if(discovery&&(!mp.discoveryActive||mp.discoverySessionId!==owner.session))throw cancelled();
  const current=(discovery?mp.discovery||[]:mp.catalog).find(e=>e.key===item.key&&e.commitSha===detail.commit_sha);
  if(!current)throw cancelled();
  const loaded={...current,md:detail.skill_md,files:[...detail.files],risk:detail.risk,statusNote:detail.status_note,contentLoaded:true};
  // A late response may serve its download caller, but must not evict the visible body.
  if(discovery&&mp.selected!==item.key)return loaded;
  if(discovery)for(const other of mp.discovery||[]){if(other!==current){other.md='';other.files=[];other.contentLoaded=false;}}
  Object.assign(current,loaded);
  return loaded;
}
