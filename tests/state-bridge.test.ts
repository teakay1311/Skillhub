import React from 'react';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { mergeReadSections, bindGroupDraft, bootstrapDtoToAppState, buildCloudRestoreRequest, groupUuidForName } from '../src/services/tauri/stateBridge';
import { isTauriProductionMode, type AppBootstrapDto } from '../src/services/tauri/tauriBackend';
import { getVisibleSkills } from '../src/services/mock/libraryService';
import { mpLocal, mpStatus } from '../src/services/mock/marketplaceService';
import { scanState, scanTracked } from '../src/services/mock/scanService';
import { AppContext, type AppActions } from '../src/state/AppContext';
import { SettingsPage } from '../src/components/pages/SettingsPage';
import { MarketplaceDetailPane } from '../src/components/pages/MarketplaceDetailPane';
import { ModalHost } from '../src/components/modals/ModalHost';
import type { AppState } from '../src/types/models';

function makeEmptyBootstrap(): AppBootstrapDto {
  return {
    workspace_uuid: 'ws-1',
    storage_root: '/Users/demo/Library/Application Support/Skill Manager',
    lang: 'Tiếng Việt',
    watch_enabled: true,
    groups: [
      {
        group_uuid: '00000000-0000-4000-8000-000000000001',
        name: 'Chưa phân nhóm',
        sort_order: 9999,
        is_system: true,
        revision: 1,
        count: 0,
      },
    ],
    skills: [],
    trash: [],
    agents: [
      {
        agent_uuid: 'ag-claude',
        adapter_key: 'claude-code',
        display_name: 'Claude Code',
        global_root: '~/.claude/skills/',
        is_custom: false,
        detected: true,
        detected_version: '1.0.0',
        ready: true,
        supports_project: true,
        installed_count: 0,
      },
    ],
    installations: [],
    scan_roots: [],
    last_scan: null,
    catalog_repos: [],
    catalog_entries: [],
    sync_connection: {
      connected: false,
      store_uuid: null,
      name: '',
      folder_path: '', state: 'disconnected', last_icloud_upload_at: null,
      status: 'Chưa đăng nhập',
      auto_sync: false,
      paused: true,
      last_local_commit_at: null,
      device_uuid: 'dev-1',
      device_name: 'MacBook',
      dataset_epoch: 1,
      remote_skill_count: 0,
      remote_bytes: null,
      conflict_backup_count: 0,
      needs_first_setup: false,
      workspace_switched_store: false,
    },
    device_profiles: [],
    conflict_backups: [],
    pending_draft: null,
    logs: [],
    capabilities: { real_backend: true, folder_sync_available: false },
  };
}

describe('StateBridge & Dual-Mode Production Translator', () => {
  it('GAP-22: hydrates genuine empty DB with zero fake seed skills', () => {
    const state = bootstrapDtoToAppState(makeEmptyBootstrap());
    expect(state.productionMode).toBe(true);
    expect(state.items).toHaveLength(0);
    expect(state.trash).toHaveLength(0);
    expect(state.groups).toEqual(['Chưa phân nhóm']);
    expect(state.agents).toHaveLength(1);
    expect(state.agents[0].uuid).toBe('ag-claude');
  });

  it('preserves stable numeric IDs across refreshes and surfaces orphan installs (§22.3)', () => {
    const dto = makeEmptyBootstrap();
    dto.skills.push({
      skill_uuid: 'sk-uuid-1',
      display_name: 'Real Skill',
      description: 'Real desc',
      group_uuid: '00000000-0000-4000-8000-000000000001',
      group_name: 'Chưa phân nhóm',
      slug: 'real-skill',
      package_hash: 'abc123',
      byte_size: 120,
      file_count: 1,
      files: ['SKILL.md'],
      skill_md: '---\nname: real-skill\ndescription: Real desc\n---\n',
      source: null,
      revision: 1,
      state: 'active',
      installed_agents: ['Claude Code'],
      status: 'ok',
      safety_status: 'clean',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    });
    dto.installations.push({
      physical_key: 'pk-orphan',
      canonical_path: '/Users/demo/.claude/skills/old-skill',
      owner_skill_uuid: null,
      owner_snapshot_name: 'Old Purged Skill',
      agent_uuid: 'ag-claude',
      agent_name: 'Claude Code',
      scope: 'Global',
      project_uuid: null,
      project_path: '',
      ownership: 'managed',
      presence: 'present',
      integrity: 'unknown',
      safety: 'valid',
      availability: 'available',
      observed_hash: 'deadbeef',
      status: 'conflict',
    });

    const first = bootstrapDtoToAppState(dto);
    expect(first.items).toHaveLength(1);
    const assignedId = first.items[0].id;
    expect(first.backendMeta?.skillUuidById[assignedId]).toBe('sk-uuid-1');
    expect(first.inst).toHaveLength(1);
    expect(first.inst[0].ownerSkillUuid).toBeNull();
    expect(first.inst[0].physicalKey).toBe('pk-orphan');

    // Refresh preserves exact numeric ID and active detail pane
    first.detail = assignedId;
    const second = bootstrapDtoToAppState(dto, first);
    expect(second.items[0].id).toBe(assignedId);
    expect(second.detail).toBe(assignedId);
  });

  it('keeps ?screen= scenario parity mode isolated from Tauri production mode', () => {
    expect(isTauriProductionMode()).toBe(false);
  });

  it('Critical #1: sets active group to "Tất cả" so imported skills appear immediately in Library', () => {
    const dto = makeEmptyBootstrap();
    dto.skills.push({
      skill_uuid: 'sk-vis-1',
      display_name: 'Visible Skill',
      description: 'Must be visible on default Library view',
      group_uuid: '00000000-0000-4000-8000-000000000001',
      group_name: 'Chưa phân nhóm',
      slug: 'visible-skill',
      package_hash: 'hash-vis-1',
      byte_size: 80,
      file_count: 1,
      files: ['SKILL.md'],
      skill_md: '---\nname: visible-skill\ndescription: Visible\n---\n',
      source: null,
      revision: 1,
      state: 'active',
      installed_agents: [],
      status: 'ok',
      safety_status: 'clean',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    });

    const state = bootstrapDtoToAppState(dto);
    expect(state.group).toBe('Tất cả');
    const visible = getVisibleSkills(state);
    expect(visible).toHaveLength(1);
    expect(visible[0].n).toBe('Visible Skill');
  });

  it('uses backend status truth for mpStatus/mpLocal/scanState in productionMode', () => {
    const dto = makeEmptyBootstrap();
    dto.skills.push({
      skill_uuid: 'sk-mp-1',
      display_name: 'My Renamed Skill',
      description: 'Desc',
      group_uuid: '00000000-0000-4000-8000-000000000001',
      group_name: 'Chưa phân nhóm',
      slug: 'orig-slug',
      package_hash: 'hash-mp-1',
      byte_size: 80,
      file_count: 1,
      files: ['SKILL.md'],
      skill_md: '---\nname: orig-slug\ndescription: Desc\n---\n',
      source: null,
      revision: 1,
      state: 'active',
      installed_agents: [],
      status: 'ok',
      safety_status: 'clean',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    });
    dto.catalog_entries.push({
      entry_id: 'e1',
      key: 'org/repo:skills/orig-slug',
      name: 'Orig Slug',
      description: 'Desc',
      repo: 'org/repo',
      category: 'Khác',
      path: 'skills/orig-slug',
      commit_sha: 'abc1234',
      rev: 'abc1234',
      date: '2026-01-01',
      license: 'MIT',
      requirements: '',
      risk: 'none',
      files: ['SKILL.md'],
      skill_md: '---\nname: orig-slug\ndescription: Desc\n---\n',
      status: 'Có cập nhật',
      status_note: 'Bản nguồn mới hơn',
      local_skill_uuid: 'sk-mp-1',
    });
    dto.last_scan = {
      run_uuid: 'run-1',
      scanned_agents: ['Claude Code'],
      include_projects: false,
      total_skills: 1,
      total_locations: 1,
      observations: [
        {
          candidate_id: 'cand-1',
          slug: 'protected-skill',
          display_name: 'Protected Skill',
          description: 'Readonly from system',
          content_hash: 'h1',
          skill_md: '---\nname: protected-skill\n---\n',
          files: ['SKILL.md'],
          state_code: 'readonly',
          status_label: 'Chỉ đọc',
          safety_reasons: [],
          has_protected: true,
          has_writable: false,
          matched_skill_uuid: null,
          source: null,
          locations: [],
        },
      ],
      errors: [],
      last_scan_at: '2026-01-01T00:00:00Z',
      cancelled: false,
    };

    const state = bootstrapDtoToAppState(dto);
    const entry = state.mp.catalog[0];
    expect(mpStatus(state, entry)).toBe('Có cập nhật');
    expect(mpLocal(state, entry)?.uuid).toBe('sk-mp-1');
    dto.catalog_repos.push({
      repo_id: 'good', repo: entry.repo, enabled: true, count: 1, state: 'Đã cập nhật',
    }, {
      repo_id: 'bad', repo: 'org/bad', enabled: true, count: 0, state: 'Lỗi',
    });
    Object.assign(state.mp, { selected: entry.key, q: 'orig', category: 'Khác', sort: 'Tên A–Z' });
    const partial = bootstrapDtoToAppState(dto, state);
    expect(partial.mp.selected).toBe(entry.key);
    expect(partial.mp.repos[1].state).toBe('Lỗi');
    expect(partial.mp.q).toBe('orig');
    expect(partial.mp.sort).toBe('Tên A–Z');
    dto.catalog_entries[0].category = 'Coding';
    const changed = bootstrapDtoToAppState(dto, partial);
    expect(changed.mp.selected).toBeNull();
    expect(changed.mp.category).toBe('Khác');
    expect(scanState(state, state.scan.observed[0])).toBe('readonly');
  });

  it('preserves CloudDeviceRecord adapterKey/customAgentUuid and deviceUuid identity', () => {
    const dto = makeEmptyBootstrap();
    dto.sync_connection.connected = true;
    dto.sync_connection.device_uuid = 'dev-this-mac';
    dto.device_profiles.push(
      {
        device_uuid: 'dev-this-mac',
        display_name: 'This Mac',
        is_current: true,
        records: [],
        updated_at: '2026-01-01T00:00:00Z',
      },
      {
        device_uuid: 'dev-other-mac',
        display_name: 'Work Mac',
        is_current: false,
        records: [
          {
            skill_uuid: 'sk-1',
            skill_name: 'Skill One',
            package_hash: 'h1',
            adapter_key: 'custom:ag-custom-1',
            agent_display_name: 'My Custom CLI',
            custom_agent_uuid: 'ag-custom-1',
            scope: 'Global',
            project_uuid: null,
            project_name: null,
          },
        ],
        updated_at: '2026-01-01T00:00:00Z',
      },
    );

    const state = bootstrapDtoToAppState(dto);
    expect(state.cloud.deviceUuid).toBe('dev-this-mac');
    const other = (state.cloud.remote?.devices || []).find(
      (d) => d.id !== state.cloud.deviceUuid,
    );
    expect(other?.id).toBe('dev-other-mac');
    expect(other?.records[0].adapterKey).toBe('custom:ag-custom-1');
    expect(other?.records[0].customAgentUuid).toBe('ag-custom-1');
  });

  it('keeps the Cloud probe count through settings refresh only for the current account', () => {
    const dto = makeEmptyBootstrap();
    Object.assign(dto.sync_connection, { connected: true, store_uuid: 'A', remote_skill_count: 0 });
    const initial = bootstrapDtoToAppState(dto);
    initial.modal = 'cloudFirst';
    initial.draft = { existing: true, remoteCount: 7 };
    dto.sync_connection.auto_sync = !dto.sync_connection.auto_sync;
    const updated = bootstrapDtoToAppState(dto, initial);
    expect(updated.cloud.auto).toBe(dto.sync_connection.auto_sync);
    expect(updated.draft).toBe(initial.draft);
    const html = renderToStaticMarkup(React.createElement(
      AppContext.Provider, { value: { state: updated } as AppActions }, React.createElement(ModalHost),
    ));
    expect(html).toContain('7 Skill');
    dto.sync_connection.store_uuid = 'B';
    const switched = bootstrapDtoToAppState(dto, updated);
    expect(switched.modal).toBeNull();
    expect(switched.draft.remoteCount).toBeUndefined();
  });

  it('GAP-22: leaks zero demo/prototype copy when rendering Production Mode UI', () => {
    const dto = makeEmptyBootstrap();
    dto.sync_connection.connected = true;
    dto.sync_connection.name = 'User';
    dto.sync_connection.folder_path = 'user@example.com';
    dto.sync_connection.remote_skill_count = 3;
    dto.catalog_entries.push({
      entry_id: 'e1',
      key: 'org/repo:skills/demo',
      name: 'Demo Skill',
      description: 'Production skill',
      repo: 'org/repo',
      category: 'Khác',
      path: 'skills/demo',
      commit_sha: 'abc1234',
      rev: 'abc1234',
      date: '2026-01-01',
      license: 'MIT',
      requirements: '',
      risk: 'none',
      files: ['SKILL.md', 'scripts/run.sh'],
      skill_md: '---\nname: demo\ndescription: Production skill\n---\n',
      status: 'Chưa tải',
      status_note: null,
      local_skill_uuid: null,
    });
    const state: AppState = bootstrapDtoToAppState(dto);
    state.mp.section = 'files';
    state.mp.file = 'scripts/run.sh';

    const noop = () => {};
    const mockActions = {
      state,
      update: noop,
      refreshFromBackend: async () => {},
      githubActivity: { operation: null, checking: false, message: '' },
      refreshGitHubStatus: async () => {}, runGitHubAction: async () => {},
      runBackend: async () => null,
      nav: noop,
      guard: noop,
      confirmDiscard: noop,
      openModal: noop,
      closeModal: noop,
      notify: noop,
      openDetail: noop,
      install: noop,
      exportSkills: noop,
      deleteGroup: noop,
      runOperation: noop,
      showResult: noop,
      mpOpen: noop,
      mpClose: noop,
      mpOpenLocal: noop,
      mpAction: noop,
      mpDownload: noop,
      mpRefresh: noop,
      cloudConnect: noop,
      cloudRun: noop,
      cloudRestore: noop,
      scanOpen: noop,
      scanStart: noop,
      replaceState: noop,
      getRawState: () => state,
    } as unknown as AppActions;

    const settingsHtml = renderToStaticMarkup(
      React.createElement(
        AppContext.Provider,
        { value: mockActions },
        React.createElement(SettingsPage),
      ),
    );
    const mpDetailHtml = renderToStaticMarkup(
      React.createElement(
        AppContext.Provider,
        { value: mockActions },
        React.createElement(MarketplaceDetailPane, { skill: state.mp.catalog[0] }),
      ),
    );
    const combined = `${settingsHtml}\n${mpDetailHtml}`;
    expect(combined).not.toMatch(/mẫu|mô phỏng|prototype|không tạo file thật/i);
    expect(settingsHtml).toContain('3 Skill');
  });

  it('Round-2 High #3/#4: hydrates scan.scope, trusts l.tracked, and builds consistent CloudRestoreRequest', () => {
    const dto = makeEmptyBootstrap();
    dto.agents.push({
      agent_uuid: 'ag-codex',
      adapter_key: 'codex',
      display_name: 'Codex',
      global_root: '~/.agents/skills/',
      is_custom: false,
      detected: true,
      detected_version: '1.0.0',
      ready: true,
      supports_project: true,
      installed_count: 0,
    });
    dto.last_scan = {
      run_uuid: 'run-2',
      scanned_agents: ['Claude Code', 'Codex'],
      include_projects: true,
      total_skills: 1,
      total_locations: 2,
      observations: [
        {
          candidate_id: 'cand-proj',
          slug: 'proj-skill',
          display_name: 'Proj Skill',
          description: 'Project scope skill',
          content_hash: 'h2',
          skill_md: '---\nname: proj-skill\n---\n',
          files: ['SKILL.md'],
          state_code: 'new',
          status_label: 'Chưa có trong Thư viện',
          safety_reasons: [],
          has_protected: false,
          has_writable: true,
          matched_skill_uuid: null,
          source: null,
          locations: [
            {
              physical_key: 'pk-1',
              path: '/Users/demo/proj/.claude/skills/proj-skill',
              agents: ['Claude Code'],
              scope: 'Project',
              project: '/Users/demo/proj',
              location_type: 'personal',
              presence: 'present',
              ownership: 'unmanaged',
              tracked: true,
            },
            {
              physical_key: 'pk-2',
              path: '/Users/demo/old-proj/.claude/skills/proj-skill',
              agents: ['Claude Code'],
              scope: 'Project',
              project: '/Users/demo/old-proj',
              location_type: 'personal',
              presence: 'present',
              ownership: 'unmanaged',
              tracked: false,
            },
          ],
        },
      ],
      errors: [],
      last_scan_at: '2026-01-01T00:00:00Z',
      cancelled: false,
    };

    const state = bootstrapDtoToAppState(dto);
    expect(state.scan.scope).toEqual({
      agents: ['Claude Code', 'Codex'],
      projects: true,
    });
    expect(state.scan.latestPaths).toBeUndefined();
    expect(scanTracked(state, state.scan.observed[0].locations[0])).toBe(true);
    expect(scanTracked(state, state.scan.observed[0].locations[1])).toBe(false);

    const payload = buildCloudRestoreRequest(state, {
      device: 'dev-remote',
      keys: ['sk-1'],
      agents: ['Claude Code'],
      agentMappings: { 'custom:old-ag': 'ag-codex' },
      projects: { p1: '/Users/demo/p1', p2: '   ' },
    });
    expect(payload.selected_agents).toEqual(['ag-claude']);
    expect(payload.agent_mappings['claude-code']).toBe('ag-claude');
    expect(payload.agent_mappings['custom:old-ag']).toBe('ag-codex');
    expect(payload.project_mappings).toEqual({ p1: '/Users/demo/p1' });
    expect(payload.include_project_scope).toBe(true);
  });

  it('Round-2 Low #1: disables Uninstall button for protected-only targets and cleans Restore modal copy', () => {
    const dto = makeEmptyBootstrap();
    dto.installations.push({
      physical_key: 'pk-prot',
      canonical_path: '/System/Library/skills/sys-skill',
      owner_skill_uuid: null,
      owner_snapshot_name: 'Sys Skill',
      agent_uuid: 'ag-claude',
      agent_name: 'Claude Code',
      scope: 'Global',
      project_uuid: null,
      project_path: '',
      ownership: 'protected',
      presence: 'present',
      integrity: 'same',
      safety: 'valid',
      availability: 'available',
      observed_hash: 'h-prot',
      status: 'ok',
    });

    const noop = () => {};
    const makeActions = (st: AppState) =>
      ({
        state: st,
        update: noop,
        refreshFromBackend: async () => {},
        runBackend: async () => null,
        nav: noop,
        guard: noop,
        confirmDiscard: noop,
        openModal: noop,
        closeModal: noop,
        notify: noop,
        openDetail: noop,
        install: noop,
        exportSkills: noop,
        deleteGroup: noop,
        runOperation: noop,
        showResult: noop,
        mpOpen: noop,
        mpClose: noop,
        mpOpenLocal: noop,
        mpAction: noop,
        mpDownload: noop,
        mpRefresh: noop,
        cloudConnect: noop,
        cloudRun: noop,
        cloudRestore: noop,
        scanOpen: noop,
        scanStart: noop,
        replaceState: noop,
        getRawState: () => st,
      }) as unknown as AppActions;

    const uninstallState = bootstrapDtoToAppState(dto);
    uninstallState.modal = 'uninstall';
    uninstallState.draft = { physicalKey: 'pk-prot', ids: [-1] };
    const uninstallHtml = renderToStaticMarkup(
      React.createElement(
        AppContext.Provider,
        { value: makeActions(uninstallState) },
        React.createElement(ModalHost),
      ),
    );
    expect(uninstallHtml).toMatch(/disabled=""[^>]*>Gỡ bỏ<\/button>|<button[^>]*disabled=""[^>]*>[^<]*Gỡ bỏ/);

    const restoreState = bootstrapDtoToAppState(dto);
    restoreState.modal = 'restore';
    restoreState.draft = { stage: 'source', file: '' };
    const restoreHtml = renderToStaticMarkup(
      React.createElement(
        AppContext.Provider,
        { value: makeActions(restoreState) },
        React.createElement(ModalHost),
      ),
    );
    expect(restoreHtml).not.toContain('snapshot của phiên');
    expect(restoreHtml).toContain('.zip');
  });

  it('Round-2 High #1: commands.rs uses emit_library_refreshed for sync_now/sync_first_setup and marks dirty on repo/device mutations', () => {
    const src = readFileSync(resolve(process.cwd(), 'src-tauri/src/commands.rs'), 'utf8');
    const getFnBody = (fnName: string) => {
      const m = src.match(new RegExp(`pub (?:async )?fn ${fnName}\\b[\\s\\S]*?\\n\\}`, 'm'));
      return m?.[0] || '';
    };
    expect(getFnBody('sync_now')).toContain('emit_library_refreshed');
    expect(getFnBody('sync_now')).not.toContain('emit_library_changed');
    expect(getFnBody('sync_first_setup')).toContain('emit_library_refreshed');
    expect(getFnBody('sync_first_setup')).not.toContain('emit_library_changed');
    for (const fn of [
      'marketplace_add_repo',
      'marketplace_toggle_repo',
      'marketplace_remove_repo',
      'device_profile_rename',
      'device_profile_remove',
    ]) {
      expect(getFnBody(fn), `${fn} must call emit_library_changed`).toContain('emit_library_changed');
    }
  });
});

it('retains active group and agent by UUID after renaming', () => {
  const dto = makeEmptyBootstrap();
  dto.groups.push({ ...dto.groups[0], group_uuid: 'qa', is_system: false, name: 'Old' });
  const state = bootstrapDtoToAppState(dto);
  state.group = 'Old';
  state.agent = 'Claude Code';
  dto.groups[1].name = 'New';
  dto.agents[0].display_name = 'Renamed';
  const next = bootstrapDtoToAppState(dto, state);
  expect([next.group, next.agent]).toEqual(['New', 'Renamed']);
});

it.each(['__proto__', 'constructor', 'toString', 'hasOwnProperty', 'Thiết kế'])(
  'retains a real group named %s through a JSON round trip and refresh', (name) => {
    const dto = makeEmptyBootstrap();
    dto.groups.push({ ...dto.groups[0], group_uuid: 'qa-special', is_system: false, name });
    const state: AppState = JSON.parse(JSON.stringify(bootstrapDtoToAppState(dto)));
    expect(state.backendMeta?.groupUuidByName[name]).toBe('qa-special');
    expect(groupUuidForName(state.backendMeta, name)).toBe('qa-special');
    state.group = name;
    dto.groups[1].name = 'Renamed';
    const next = bootstrapDtoToAppState(dto, state);
    expect(next.group).toBe('Renamed');
    expect(groupUuidForName(JSON.parse(JSON.stringify(next.backendMeta)), name)).toBeUndefined();
    expect(groupUuidForName(next.backendMeta, 'Chưa phân nhóm')).toBe(dto.groups[0].group_uuid);
  },
);

it('keeps the metadata draft on the selected UUID when its old name is reused', () => {
  const dto = makeEmptyBootstrap();
  const original = { ...dto.groups[0], group_uuid: 'qa', is_system: false, name: 'Design' };
  dto.groups.push(original);
  const state = bootstrapDtoToAppState(dto);
  state.modal = 'metadata';
  state.draft = { group: 'Design', originalGroupUuid: 'qa', selectedGroupUuid: 'qa' };
  dto.groups.push({ ...original, group_uuid: 'other' });
  original.name = 'Renamed';
  const render = () => renderToStaticMarkup(
    React.createElement(
      AppContext.Provider,
      { value: { state: bootstrapDtoToAppState(dto, state) } as AppActions },
      React.createElement(ModalHost),
    ),
  );
  expect(render()).toContain('<option value="Renamed" selected="">');
  dto.groups.splice(1, 1);
  expect(render()).toContain('<option value="" selected="">');
});

it('keeps direct URL results usable after a catalog reload', () => {
  const dto = makeEmptyBootstrap();
  const state = bootstrapDtoToAppState(dto);
  state.modal = 'mpSaved';
  state.draft = { key: 'external', snapshot: { key: 'external', n: 'Direct QA' } };
  const next = bootstrapDtoToAppState(dto, state);
  const markup = renderToStaticMarkup(
    React.createElement(
      AppContext.Provider,
      { value: { state: next } as AppActions },
      React.createElement(ModalHost),
    ),
  );
  expect(markup).toContain('Direct QA');
  expect(markup).toContain('Mở thư viện');
});

describe('Group identity across library refreshes', () => {
  it.each(['group', 'move', 'import'] as const)('preserves the original %s draft when a name is reused', modal => {
    const dto = makeEmptyBootstrap();
    const name = '__proto__';
    dto.groups.push({ ...dto.groups[0], group_uuid: 'original', name, is_system: false, revision: 4 });
    const start = bootstrapDtoToAppState(dto);
    start.backendMeta!.skillUuidById = { 1: 'a', 2: 'b' };
    start.modal = modal;
    start.draft = { mode: 'edit', old: name, group: name, ids: [1, 2] };
    bindGroupDraft(start, modal, start.draft);

    dto.groups[1].name = 'Renamed';
    dto.groups.push({ ...dto.groups[1], group_uuid: 'replacement', name });
    const next = bootstrapDtoToAppState(dto, start);
    expect(groupUuidForName(next.backendMeta, name)).toBe('replacement');
    expect(next.draft.workspaceUuid).toBe('ws-1');
    if (modal === 'group') {
      expect(next.draft).toMatchObject({ originalGroupUuid: 'original', old: name, expectedGroupRevision: 4 });
    } else {
      expect(next.draft.selectedGroupUuid).toBe('original');
      if (modal === 'move') expect(next.draft.skillUuids).toEqual(['a', 'b']);
    }
    expect(next.backendMeta!.groupsByUuid.original.name).toBe('Renamed');
    dto.groups.splice(1, 1);
    const deleted = bootstrapDtoToAppState(dto, next);
    expect(deleted.backendMeta!.groupsByUuid.original).toBeUndefined();
    expect(deleted.draft).toBe(next.draft);
  });
});

it('preserves drafts while refreshing pending conflict and defaults legacy status to false', () => {
  const dto = makeEmptyBootstrap();
  let state = bootstrapDtoToAppState(dto);
  state.modal = 'metadata';
  state.draft = { name: 'unsaved' };
  const draft = state.draft;
  dto.sync_connection.pending_conflict = true;
  state = bootstrapDtoToAppState(dto, state);
  expect(state.cloud.conflict).toBe(true);
  expect(state.draft).toBe(draft);
  dto.sync_connection.pending_conflict = false;
  expect(bootstrapDtoToAppState(dto, state).cloud.conflict).toBe(false);
  delete dto.sync_connection.pending_conflict;
  expect(bootstrapDtoToAppState(dto, state).cloud.conflict).toBe(false);
});

it('folder connection shows both explicit setup choices without account login', () => {
  const state = bootstrapDtoToAppState(makeEmptyBootstrap());
  state.modal = 'cloudConnect'; state.draft = {};
  const html = renderToStaticMarkup(React.createElement(AppContext.Provider, { value: { state, closeModal: () => {}, cloudConnect: () => {} } as unknown as AppActions }, React.createElement(ModalHost)));
  expect(html).toContain('Tạo kho đồng bộ mới');
  expect(html).toContain('Kết nối kho hiện có');
  expect(html).not.toContain('Google');
  expect(html).not.toContain('SKILL_MANAGER_GOOGLE');
});


it('catalog provenance and refresh readback preserve draft/filter and reset loading only on workspace change', () => {
  const dto = makeEmptyBootstrap();
  dto.catalog_repos = [{ repo_id: 'source', repo: 'anthropics/skills', enabled: true, state: 'Bundled', count: 0,
    data_origin: 'bundled', snapshot_built_at: '2026-12-17T00:00:00Z', last_checked_at: null,
    next_refresh_at: null, last_error_code: null }];
  const prev = bootstrapDtoToAppState(dto);
  prev.mp.refreshing = true; prev.mp.q = 'writing'; prev.mp.category = 'Nội dung';
  prev.modal = 'metadata'; prev.draft = { name: 'UNSAVED' };
  prev.editor = { id: 1, mode: 'edit', text: 'UNSAVED EDITOR' };
  const next = bootstrapDtoToAppState(dto, prev);
  expect(next.mp.repos[0].dataOrigin).toBe('bundled');
  expect(next.mp.repos[0].snapshotBuiltAt).toBe('2026-12-17T00:00:00Z');
  expect(next.mp.refreshing).toBe(true); expect(next.mp.q).toBe('writing'); expect(next.mp.category).toBe('Nội dung');
  expect(next.modal).toBe('metadata'); expect(next.draft).toBe(prev.draft); expect(next.editor).toBe(prev.editor);
  dto.catalog_repos[0].last_error_code = 'RATE_LIMITED';
  dto.catalog_repos[0].next_refresh_at = new Date(Date.now() + 60_000).toISOString();
  expect(bootstrapDtoToAppState(dto, next).mp.connection).toBe('rate');
  dto.workspace_uuid = 'other-workspace';
  expect(bootstrapDtoToAppState(dto, next).mp.refreshing).toBe(false);
});

describe('System consistency summary reader',()=>{
  const entry=()=>({entry_id:'e-summary',key:'qa/source:skills/summary',name:'Summary',description:'Metadata',repo:'qa/source',category:'Khác',path:'skills/summary',commit_sha:'1'.repeat(40),rev:'1111111',date:'2026-12-17',license:'MIT',requirements:'',risk:'none' as const,files:['SKILL.md'],skill_md:'Body searchable only after loading',status:'Chưa tải',status_note:null,local_skill_uuid:null});
  it('preserves loaded content only for the same workspace, root and commit',()=>{
    const dto=makeEmptyBootstrap();dto.catalog_entries=[entry()];dto.catalog_repos=[{repo_id:'r',repo:'qa/source',enabled:true,state:'Live',count:1}];
    const original=bootstrapDtoToAppState(dto);expect(original.mp.catalog[0].contentLoaded).toBe(true);
    dto.capabilities.summary_payload=true;dto.catalog_entries[0].skill_md='';dto.catalog_entries[0].files=[];
    const summary=bootstrapDtoToAppState(dto,original);expect(summary.mp.catalog[0].md).toContain('Body searchable');expect(summary.mp.catalog[0].contentLoaded).toBe(true);
    dto.catalog_entries[0].commit_sha='2'.repeat(40);expect(bootstrapDtoToAppState(dto,summary).mp.catalog[0].contentLoaded).toBe(false);
    dto.catalog_entries[0].commit_sha='1'.repeat(40);dto.storage_root='/qa/other-root';original.mp.discoveryActive=true;original.mp.discovery=[original.mp.catalog[0]];
    const moved=bootstrapDtoToAppState(dto,original);expect(moved.mp.catalog[0].md).toBe('');expect(moved.mp.discoveryActive).toBe(false);expect(moved.mp.discovery).toEqual([]);
  });
  it('does not label a writable root as a detected application',()=>{
    const dto=makeEmptyBootstrap();dto.agents[0].detected=false;dto.agents[0].ready=true;dto.agents[0].skills_readable=true;
    const state=bootstrapDtoToAppState(dto);expect(state.agents[0].found).toBe(false);expect(state.agents[0].skillsReadable).toBe(true);
  });
});

it('escalates queued catalog reads when a library mutation requests a full snapshot',()=>{
  expect(mergeReadSections(['catalog'],[])).toEqual([]);
  expect(mergeReadSections([],['catalog'])).toEqual([]);
  expect(mergeReadSections(['catalog'],['library','catalog'])).toEqual(['catalog','library']);
});
