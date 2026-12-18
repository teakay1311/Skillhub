import React from 'react';
import { setImmediate } from 'node:timers/promises';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createInitialAppState } from '../src/data/fixtures';
import { applyMarketplaceDetail, bootstrapDtoToAppState } from '../src/services/tauri/stateBridge';
import { tauriBackend, type AppBootstrapDto, type CatalogEntryDto, type SkillDto } from '../src/services/tauri/tauriBackend';
import { AppContext, AppProvider, useApp, type AppActions } from '../src/state/AppContext';
import { useMarketplaceModalContent } from '../src/components/modals/MarketplaceModals';
import { MarketplaceDetailPane } from '../src/components/pages/MarketplaceDetailPane';
import type { AppState, MarketplaceSkill } from '../src/types/models';

afterEach(() => vi.restoreAllMocks());

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}

function discovery(state: AppState) {
  state.productionMode = true;
  state.library = '/qa/marketplace/library';
  state.backendMeta = { ...state.backendMeta, workspaceUuid: 'qa-marketplace' } as AppState['backendMeta'];
  const make = (letter: string): MarketplaceSkill => ({
    ...createInitialAppState().mp.catalog[0],
    key: `qa/repo-${letter}:skills/${letter}`, entryId: `discovery:${letter}`,
    repo: `qa/repo-${letter}`, path: `skills/${letter}`, n: `QA Skill ${letter.toUpperCase()}`,
    commitSha: letter.repeat(40), rev: letter.repeat(7), license: 'MIT', req: `Requirement ${letter}`,
    md: '', files: [], contentLoaded: false, risk: 'none', statusNote: null,
    backendStatus: 'Chưa tải', localSkillUuid: null,
  });
  const a = make('a'); const b = make('b');
  Object.assign(state.mp, {
    discovery: [a, b], discoveryActive: true, discoverySessionId: 'qa-session',
    discoveryQuery: 'qa skills', discoveryPage: 2, discoveryPaused: true,
    discoveryHasNext: true, discoveryMessage: 'Verified 2/10', selected: b.key,
  });
  const owner = { workspace: 'qa-marketplace', root: state.library, session: 'qa-session' };
  return { state, a, b, owner };
}

function detail(p: MarketplaceSkill): CatalogEntryDto {
  return {
    entry_id: p.entryId!, key: p.key, name: p.n, description: p.d, repo: p.repo,
    category: p.g, path: p.path, commit_sha: p.commitSha!, rev: p.rev, date: p.date,
    license: p.license, requirements: p.req, risk: p.key.includes('repo-a:') ? 'review' : 'none',
    files: ['SKILL.md', `${p.path.split('/').at(-1)}.txt`], skill_md: `Verified body for ${p.n}`,
    status: 'Chưa tải', status_note: `Verified ${p.n}`,
  };
}

function summary(state: AppState) {
  return JSON.stringify({ ...state.mp, discovery: state.mp.discovery?.map(
    ({ md, files, contentLoaded, risk, statusNote, ...metadata }) => metadata,
  ) });
}

function unrelated(state: AppState) {
  return JSON.stringify({
    items: state.items, trash: state.trash, inst: state.inst, groups: state.groups,
    agents: state.agents, scan: state.scan, cloud: state.cloud, draft: state.draft,
  });
}

function bootstrap(): AppBootstrapDto {
  return {
    workspace_uuid: 'qa-marketplace', storage_root: '/qa/marketplace/library', lang: 'Tiếng Việt',
    watch_enabled: false, groups: [], skills: [], trash: [], agents: [], installations: [],
    scan_roots: [], last_scan: null, catalog_repos: [], catalog_entries: [],
    sync_connection: {
      connected: false, name: '', folder_path: '', state: 'disconnected', status: 'Disconnected',
      auto_sync: false, paused: true, device_uuid: 'qa-device', device_name: 'QA', dataset_epoch: 1,
      remote_skill_count: 0, conflict_backup_count: 0, needs_first_setup: false, workspace_switched_store: false,
    },
    device_profiles: [], conflict_backups: [], pending_draft: null, logs: [], capabilities: {},
  };
}

function provider() {
  let actions!: AppActions;
  const Capture = () => { actions = useApp(); return null; };
  renderToStaticMarkup(<AppProvider><Capture /></AppProvider>);
  const state = actions.getRawState();
  Object.assign(state, bootstrapDtoToAppState(bootstrap(), state));
  const fixture = discovery(state);
  const requests = new Map([fixture.a, fixture.b].map(p => [p.key, deferred<CatalogEntryDto>()]));
  const request = vi.spyOn(tauriBackend, 'marketplaceEntryDetail').mockImplementation(key => requests.get(key)!.promise);
  return { ...fixture, actions, request, requests };
}

function renderModal(actions: AppActions) {
  const state = actions.getRawState();
  const Content = () => {
    const modal = useMarketplaceModalContent(state.modal!);
    return <>{modal?.body}{modal?.foot}</>;
  };
  return renderToStaticMarkup(<AppContext.Provider value={{ ...actions, state }}><Content /></AppContext.Provider>);
}

describe('Marketplace pinned detail response ownership', () => {
  it.each(['B first', 'A first'])('keeps selected B content and unrelated state when %s', order => {
    const { state, a, b, owner } = discovery(createInitialAppState());
    const beforeSummary = summary(state); const beforeUnrelated = unrelated(state);
    const responseA = detail(a);
    let returnedA: MarketplaceSkill;
    if (order === 'A first') returnedA = applyMarketplaceDetail(state, a, responseA, owner);
    applyMarketplaceDetail(state, b, detail(b), owner);
    const beforeB = structuredClone(b);
    if (order === 'B first') returnedA = applyMarketplaceDetail(state, a, responseA, owner);
    expect(b).toEqual(beforeB);
    expect(b.md).toBe(detail(b).skill_md); expect(b.files).toEqual(detail(b).files);
    expect(b.contentLoaded).toBe(true); expect(a.contentLoaded).toBe(false);
    expect(returnedA!).toMatchObject({ md: detail(a).skill_md, files: detail(a).files, contentLoaded: true });
    expect(returnedA!).not.toBe(a); expect(returnedA!.files).not.toBe(responseA.files);
    expect(state.mp.selected).toBe(b.key);
    expect(summary(state)).toBe(beforeSummary); expect(unrelated(state)).toBe(beforeUnrelated);
    // A snapshot used by a download/modal survives subsequent body eviction.
    state.mp.selected = a.key;
    const savedB = { ...b, files: [...b.files] };
    applyMarketplaceDetail(state, a, detail(a), owner);
    expect(b.md).toBe(''); expect(b.files).toEqual([]); expect(b.contentLoaded).toBe(false);
    expect(savedB.md).toBe(detail(b).skill_md); expect(savedB.files).toEqual(detail(b).files);
    expect(returnedA!.md).toBe(detail(a).skill_md); expect(returnedA!.files).toEqual(detail(a).files);
  });

  it.each(['workspace', 'root', 'session', 'key', 'commit', 'removed', 'replaced commit', 'inactive']) (
    'rejects a stale %s before changing state', reason => {
      const { state, a, owner } = discovery(createInitialAppState());
      const response = detail(a);
      if (reason === 'workspace') state.backendMeta!.workspaceUuid = 'other';
      if (reason === 'root') state.library = '/qa/other';
      if (reason === 'session') state.mp.discoverySessionId = 'other';
      if (reason === 'key') response.key = 'other';
      if (reason === 'commit') response.commit_sha = 'c'.repeat(40);
      if (reason === 'removed') state.mp.discovery = state.mp.discovery!.filter(p => p !== a);
      if (reason === 'replaced commit') state.mp.discovery = [{ ...a, commitSha: 'c'.repeat(40) }];
      if (reason === 'inactive') state.mp.discoveryActive = false;
      const before = JSON.stringify(state);
      expect(() => applyMarketplaceDetail(state, a, response, owner)).toThrow(expect.objectContaining({ code: 'CANCELLED' }));
      expect(JSON.stringify(state)).toBe(before);
    },
  );

  it('preserves saved-catalog loading even when another row is selected', () => {
    const { state, a, b, owner } = discovery(createInitialAppState());
    const catalogItem = { ...a, entryId: 'saved-entry' };
    state.mp.catalog = [catalogItem]; state.mp.discoveryActive = false;
    b.md = 'Keep discovery body'; b.files = ['SKILL.md']; b.contentLoaded = true;
    const beforeB = structuredClone(b);
    applyMarketplaceDetail(state, catalogItem, detail(catalogItem), owner);
    expect(catalogItem.md).toBe(detail(catalogItem).skill_md); expect(catalogItem.contentLoaded).toBe(true);
    expect(b).toEqual(beforeB);
  });

  it('reuses pending A across A → B → A and publishes only the final selection', async () => {
    const h = provider();
    h.actions.mpOpen(h.a); h.actions.mpOpen(h.b); h.actions.mpOpen(h.a);
    expect(h.request.mock.calls).toEqual([[h.a.key, h.a.commitSha, 'qa-session'], [h.b.key, h.b.commitSha, 'qa-session']]);
    h.requests.get(h.a.key)!.resolve(detail(h.a)); await setImmediate();
    const beforeA = structuredClone(h.a);
    h.requests.get(h.b.key)!.resolve(detail(h.b)); await setImmediate();
    expect(h.a).toEqual(beforeA); expect(h.a.md).toBe(detail(h.a).skill_md);
    expect(h.state.mp.selected).toBe(h.a.key); expect(h.b.contentLoaded).toBe(false);
    h.state.mp.section = 'content';
    const html = renderToStaticMarkup(<AppContext.Provider value={{ ...h.actions, state: h.state }}>
      <MarketplaceDetailPane skill={h.a} />
    </AppContext.Provider>);
    expect(html).toContain(detail(h.a).skill_md); expect(html).not.toContain('Đang nạp nội dung');
  });

  it('does not repopulate discovery after the detail pane closes', async () => {
    const h = provider(); h.actions.mpOpen(h.a); h.actions.mpClose();
    const before = JSON.stringify(h.state.mp);
    h.requests.get(h.a.key)!.resolve(detail(h.a)); await setImmediate();
    expect(JSON.stringify(h.state.mp)).toBe(before);
    expect(h.state.mp.selected).toBeNull(); expect(h.a.contentLoaded).toBe(false);
  });

  it.each(['saved', 'review'])('uses A from pending detail through download and the %s modal while B is selected', async outcome => {
    const h = provider();
    const responseA = detail(h.a);
    const downloaded: SkillDto = {
      skill_uuid: 'qa-saved-a', display_name: h.a.n, description: h.a.d,
      group_uuid: '00000000-0000-4000-8000-000000000001', group_name: 'Chưa phân nhóm',
      slug: 'qa-skill-a', package_hash: 'a'.repeat(64), byte_size: 100, file_count: responseA.files.length,
      files: responseA.files, skill_md: responseA.skill_md, revision: 1, state: 'active',
      installed_agents: [], status: 'ok', safety_status: 'valid', created_at: '', updated_at: '',
      source: {
        provider: 'GitHub', repo: h.a.repo, path: h.a.path, ref: '', commit_sha: h.a.commitSha!,
        rev: h.a.rev, package_hash: 'a'.repeat(64), upstream_base_hash: 'a'.repeat(64),
        license: h.a.license, requirements: h.a.req, key: h.a.key,
      },
    };
    const readback = bootstrap();
    if (outcome === 'saved') readback.skills = [downloaded];
    const download = vi.spyOn(tauriBackend, 'marketplaceDownload');
    if (outcome === 'saved') download.mockResolvedValue(downloaded);
    else download.mockRejectedValue({ code: 'REVIEW_REQUIRED', message: 'Review QA package' });
    const read = vi.spyOn(tauriBackend, 'appReadState').mockImplementation(async (_, id) => ({
      workspace_uuid: 'qa-marketplace', storage_root: h.state.library, dataset_generation: 1, request_id: id, data: readback,
    }));
    h.actions.mpOpen(h.a);
    const saving = h.actions.mpDownload(h.a);
    h.actions.mpOpen(h.b);
    h.requests.get(h.b.key)!.resolve(detail(h.b)); await setImmediate();
    const beforeB = structuredClone(h.b);
    h.requests.get(h.a.key)!.resolve(detail(h.a)); await saving; await setImmediate();
    expect(download).toHaveBeenCalledExactlyOnceWith({
      repo: h.a.repo, path: h.a.path, commit_sha: h.a.commitSha, files: detail(h.a).files,
      license: h.a.license, requirements: h.a.req, accept_review_risk: false, conflict_action: null,
    });
    expect(h.request).toHaveBeenCalledTimes(2);
    const current = h.actions.getRawState();
    expect(current.mp.selected).toBe(h.b.key); expect(current.mp.discovery![1]).toEqual(beforeB);
    expect(current.modal).toBe(outcome === 'saved' ? 'mpSaved' : 'mpReview');
    expect(current.draft.snapshot).toMatchObject({ key: h.a.key, commitSha: h.a.commitSha, md: detail(h.a).skill_md, files: detail(h.a).files });
    if (outcome === 'saved') expect(current.draft.snapshot.localSkillUuid).toBe(downloaded.skill_uuid);
    else expect(current.draft.accepted).not.toBe(true);
    const html = renderModal(h.actions);
    expect(html).toContain(h.a.n); expect(html).not.toContain(h.b.n);
    if (outcome === 'saved') expect(current.items).toEqual([expect.objectContaining({
      uuid: downloaded.skill_uuid, md: responseA.skill_md, files: responseA.files,
      source: expect.objectContaining({ key: h.a.key, commitSha: h.a.commitSha }),
    })]);
    else expect(current.items).toEqual([]);
    expect(current.inst).toEqual([]);
    expect(read).toHaveBeenCalledTimes(outcome === 'saved' ? 1 : 0);
  });
});
