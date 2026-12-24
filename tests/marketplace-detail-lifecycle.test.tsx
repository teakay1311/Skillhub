import React from 'react';
import { setImmediate } from 'node:timers/promises';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createInitialAppState } from '../src/data/fixtures';
import { bootstrapDtoToAppState } from '../src/services/tauri/stateBridge';
import { tauriBackend, type AppBootstrapDto, type CatalogEntryDto } from '../src/services/tauri/tauriBackend';
import { AppContext, AppProvider, useApp, type AppActions } from '../src/state/AppContext';
import { MarketplaceDetailPane } from '../src/components/pages/MarketplaceDetailPane';
import type { AppState, MarketplaceSkill } from '../src/types/models';
import { mpGet } from '../src/services/mock/marketplaceService';

const hooks = vi.hoisted(() => ({ effects: [] as Array<() => unknown>, renderRequests: vi.fn() }));
vi.mock('react', async load => {
  const actual = await load<typeof import('react')>();
  return { ...actual, useEffect: (fn: () => unknown) => { hooks.effects.push(fn); },
    useState: (initial: unknown) => {
      const [value, setValue] = actual.useState(initial);
      return [value, (next: unknown) => { hooks.renderRequests(); setValue(next); }];
    } };
});
beforeEach(() => { hooks.effects = []; hooks.renderRequests.mockClear(); vi.stubGlobal('window', { setTimeout: () => 0, clearTimeout: () => {} }); });
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

function deferred<T>() {
  let resolve!: (value: T) => void, reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
function detail(p: MarketplaceSkill): CatalogEntryDto {
  return { entry_id: p.entryId!, key: p.key, name: p.n, description: p.d, repo: p.repo,
    category: p.g, path: p.path, commit_sha: p.commitSha!, rev: p.rev, date: p.date,
    license: p.license, requirements: p.req, risk: 'none', files: ['SKILL.md', 'data.txt'],
    skill_md: `Verified body ${p.n}`, status: 'Chưa tải', status_note: null };
}
function fixture(discovery = false) {
  let actions!: AppActions;
  const Capture = () => { actions = useApp(); return null; };
  renderToStaticMarkup(<AppProvider><Capture /></AppProvider>);
  const state = actions.getRawState();
  state.productionMode = true; state.library = '/qa/detail/library'; state.page = 'marketplace';
  state.backendMeta = { ...state.backendMeta, workspaceUuid: 'qa-detail' } as AppState['backendMeta'];
  const rows = ['a', 'b'].map(letter => ({ ...state.mp.catalog[0], key: `qa/repo:${letter}`,
    entryId: discovery ? `discovery:${letter}` : `saved-${letter}`, repo: 'qa/repo', n: letter.toUpperCase(),
    path: `skills/${letter}`, commitSha: letter.repeat(40), rev: letter.repeat(7),
    md: '', files: [], contentLoaded: false, backendStatus: 'Chưa tải', risk: 'none',
  } as MarketplaceSkill));
  const [a, b] = rows;
  Object.assign(state.mp, { catalog: discovery ? [] : rows, discovery: discovery ? rows : [],
    discoveryActive: discovery, discoverySessionId: discovery ? 'qa-session' : undefined,
    repos: [{ repo: 'qa/repo', enabled: true, count: 2, state: 'Đã cập nhật' }],
    q: '', category: 'Tất cả', status: 'Tất cả', selected: null });
  const requests: ReturnType<typeof deferred<CatalogEntryDto>>[] = [];
  const request = vi.spyOn(tauriBackend, 'marketplaceEntryDetail').mockImplementation(() => {
    const job = deferred<CatalogEntryDto>(); requests.push(job); return job.promise;
  });
  const pane = (section: 'content' | 'files' = 'content') => {
    state.mp.section = section;
    const p = mpGet(state, state.mp.selected)!;
    return renderToStaticMarkup(<AppContext.Provider value={{ ...actions, state }}><MarketplaceDetailPane skill={p} /></AppContext.Provider>);
  };
  const boot = hooks.effects.find(fn => fn.toString().includes('subscribeEvents'))!;
  return { state, actions, a, b, request, requests, pane, cleanup: () => boot() as () => void };
}
function readback(h: ReturnType<typeof fixture>, commit = h.state.mp.catalog[0].commitSha) {
  const dto: AppBootstrapDto = {
    workspace_uuid: 'qa-detail', storage_root: '/qa/detail/library', lang: 'Tiếng Việt', watch_enabled: false,
    groups: [], skills: [], trash: [], agents: [], installations: [], scan_roots: [], last_scan: null,
    catalog_repos: [{ repo_id: 'qa-repo', repo: 'qa/repo', enabled: true, count: 2, state: 'Đã cập nhật' }],
    catalog_entries: h.state.mp.catalog.map((p, i) => ({ ...detail(p), commit_sha: i ? p.commitSha! : commit! })),
    sync_connection: { connected: false, name: '', folder_path: '', state: 'disconnected', status: '',
      auto_sync: false, paused: true, device_uuid: 'qa-device', device_name: 'QA', dataset_epoch: 1,
      remote_skill_count: 0, conflict_backup_count: 0, needs_first_setup: false, workspace_switched_store: false },
    device_profiles: [], conflict_backups: [], pending_draft: null, logs: [], capabilities: { summary_payload: true },
  };
  Object.assign(h.state, bootstrapDtoToAppState(dto, h.state));
}
function linked(state: AppState) {
  const { mp, toast, logs, ...other } = state;
  return JSON.stringify(other);
}

async function pendingCancel(h: ReturnType<typeof fixture>) {
  const cancel = deferred<void>();
  const cancelRequest = vi.spyOn(tauriBackend, 'importCancel')
    .mockRejectedValueOnce({ code: 'IPC_FAILED', message: 'Initial cancel failed' })
    .mockReturnValueOnce(cancel.promise).mockResolvedValue(undefined);
  h.actions.openModal('import', { stagingId: 'qa-staging', workspaceUuid: 'qa-detail' });
  h.actions.closeModal(); await setImmediate();
  expect(cancelRequest).toHaveBeenCalledTimes(1);
  h.actions.openModal('storage', { path: '/qa/detail/library' }); h.state.toast = '';
  return { cancel, cancelRequest };
}

function updateTarget(h: ReturnType<typeof fixture>, explicit = true) {
  h.a.localSkillUuid = explicit ? 'qa-existing-a' : null;
  h.a.backendStatus = 'Có cập nhật';
  Object.assign(h.state.items[0], { uuid: 'qa-existing-a', packageHash: '1'.repeat(64),
    source: { repo: h.a.repo, path: h.a.path, rev: 'old', commitSha: 'c'.repeat(40), baseMD: 'Original' } });
}
describe('RRV-01 original update identity across the first await', () => {
  it.each(['unchanged', 'local-save', 'readback'] as const)('pins initial hash through pending detail: %s', async change => {
    const h = fixture(); updateTarget(h); h.actions.mpAction(h.a);
    expect(h.state.modal).toBe('mpUpdate');
    const write = vi.spyOn(tauriBackend, 'marketplaceUpdateSkill').mockRejectedValue({ code: 'VALIDATION_ERROR', message: 'Preserve local edit' });
    const saving = h.actions.mpDownload(h.a, true);
    if (change === 'local-save') h.actions.update(s => { s.items[0].packageHash = '2'.repeat(64); });
    if (change === 'readback') h.actions.replaceState({ ...h.state, items: h.state.items.map((x,i) => i ? x : { ...x, packageHash: '2'.repeat(64) }) }, false);
    h.requests[0].resolve({ ...detail(h.a), status: 'Có cập nhật', local_skill_uuid: 'qa-existing-a' });
    await saving; await setImmediate();
    expect(write).toHaveBeenCalledExactlyOnceWith('qa-existing-a', 'a'.repeat(40), '1'.repeat(64), false);
    expect(h.actions.getRawState().items[0].packageHash).toBe((change === 'unchanged' ? '1' : '2').repeat(64));
    const originalArgs = write.mock.calls[0];
    write.mockClear(); h.actions.mpAction(h.a);
    await h.actions.mpDownload(h.a, true); await setImmediate();
    expect(write).toHaveBeenCalledExactlyOnceWith('qa-existing-a', 'a'.repeat(40), (change === 'unchanged' ? '1' : '2').repeat(64), false);
    console.log('RRV01_ACTION', JSON.stringify({ change, originalArgs, retryArgs: write.mock.calls[0] }));
  });

  it.each(['unchanged', 'local-save', 'readback'] as const)('retains source-based discovery update when snapshot has no UUID: %s', async change => {
    const h = fixture(true); updateTarget(h, false); h.actions.mpAction(h.a);
    expect(h.state.modal).toBe('mpUpdate');
    const download = vi.spyOn(tauriBackend, 'marketplaceDownload').mockRejectedValue({message:'Unexpected download'});
    const write = vi.spyOn(tauriBackend, 'marketplaceUpdateSkill').mockRejectedValue({code:'VALIDATION_ERROR',message:'Keep local'});
    const saving = h.actions.mpDownload(h.a, true);
    if (change === 'local-save') h.actions.update(s => { s.items[0].packageHash = '2'.repeat(64); });
    if (change === 'readback') h.actions.replaceState({ ...h.state, items: h.state.items.map((x,i)=>i?x:{...x,packageHash:'2'.repeat(64)}) }, false);
    h.requests[0].resolve({ ...detail(h.a), status: 'Có cập nhật' });
    await saving; await setImmediate();
    expect(write).toHaveBeenCalledExactlyOnceWith('qa-existing-a', 'a'.repeat(40), '1'.repeat(64), false);
    expect(download).not.toHaveBeenCalled();
  });

  it.each(['explicit-missing', 'no-source-match', 'missing-hash', 'missing-item-uuid'] as const)('validates invalid initial target without fallback write: %s', async invalid => {
    const h = fixture(true); updateTarget(h); h.a.contentLoaded = true; h.a.files = ['SKILL.md'];
    if (invalid === 'explicit-missing') h.a.localSkillUuid = 'missing-a';
    if (invalid === 'no-source-match') { h.a.localSkillUuid = null; h.state.items[0].source = undefined; }
    if (invalid === 'missing-hash') h.state.items[0].packageHash = '';
    if (invalid === 'missing-item-uuid') { h.a.localSkillUuid = null; h.state.items[0].uuid = undefined; }
    const before = structuredClone(h.state.items);
    const download = vi.spyOn(tauriBackend, 'marketplaceDownload').mockRejectedValue({message:'Unexpected download'});
    const write = vi.spyOn(tauriBackend, 'marketplaceUpdateSkill').mockRejectedValue({message:'Unexpected update'});
    await h.actions.mpDownload(h.a, true); await setImmediate();
    expect(write).not.toHaveBeenCalled(); expect(download).not.toHaveBeenCalled(); expect(h.request).not.toHaveBeenCalled();
    expect(h.state.modal).toBe('error'); expect(h.state.draft.message).toBe('Skill đã thay đổi. Vui lòng mở lại bản cập nhật.');
    expect(hooks.renderRequests).toHaveBeenCalledOnce();
    expect(h.state.items).toEqual(before);
  });

  it('does not retarget when detail identifies a different local UUID', async () => {
    const h=fixture(); updateTarget(h);
    const write=vi.spyOn(tauriBackend,'marketplaceUpdateSkill').mockRejectedValue({message:'Keep original'});
    const saving=h.actions.mpDownload(h.a,true);
    h.requests[0].resolve({...detail(h.a),local_skill_uuid:'different-b',status:'Có cập nhật'});
    await saving;await setImmediate();
    expect(write).toHaveBeenCalledExactlyOnceWith('qa-existing-a','a'.repeat(40),'1'.repeat(64),false);
  });

  it('keeps initial UUID/hash across both detail and cancel awaits', async () => {
    const h=fixture();updateTarget(h);const {cancel}=await pendingCancel(h);
    const write=vi.spyOn(tauriBackend,'marketplaceUpdateSkill').mockRejectedValue({message:'Keep original'});
    const saving=h.actions.mpDownload(h.a,true);h.state.items[0].packageHash='2'.repeat(64);
    h.requests[0].resolve({...detail(h.a),local_skill_uuid:'qa-existing-a',status:'Có cập nhật'});await saving;
    expect(write).not.toHaveBeenCalled();h.state.items[0].packageHash='3'.repeat(64);cancel.resolve();await setImmediate();
    expect(write).toHaveBeenCalledExactlyOnceWith('qa-existing-a','a'.repeat(40),'1'.repeat(64),false);
  });

  it('retains download intent when detail resolves a local item', async () => {
    const h=fixture();updateTarget(h);
    const write=vi.spyOn(tauriBackend,'marketplaceUpdateSkill').mockRejectedValue({message:'Unexpected update'});
    const download=vi.spyOn(tauriBackend,'marketplaceDownload').mockRejectedValue({code:'REVIEW_REQUIRED',message:'Review'});
    const saving=h.actions.mpDownload(h.a,false);
    h.requests[0].resolve({...detail(h.a),local_skill_uuid:'qa-existing-a',status:'Có cập nhật'});
    await saving;await setImmediate();
    expect(write).not.toHaveBeenCalled();expect(download).toHaveBeenCalledOnce();
    expect(download.mock.calls[0][0].files).toEqual(['SKILL.md','data.txt']);
  });
});

describe('RR-01 action owner and runner preflight', () => {
  it.each(['select-B', 'close-pane'] as const)('pins cached A files while waiting for cancel and %s clears discovery bodies', async navigation => {
    const h = fixture(true); h.a.contentLoaded = true; h.a.files = ['SKILL.md', 'a.txt']; h.a.md = 'Cached A';
    const { cancel } = await pendingCancel(h);
    const beforeItems = structuredClone(h.state.items); const beforeInst = structuredClone(h.state.inst);
    const write = vi.spyOn(tauriBackend, 'marketplaceDownload').mockRejectedValue({ code: 'REVIEW_REQUIRED', message: 'Review' });
    await h.actions.mpDownload(h.a);
    if (navigation === 'select-B') { h.actions.mpOpen(h.b); h.requests[0].resolve(detail(h.b)); await setImmediate(); }
    else h.actions.mpClose();
    expect(h.a.files).toEqual([]);
    const beforeB = structuredClone(h.b); const selected = h.state.mp.selected;
    cancel.resolve(); await setImmediate();
    expect(write).toHaveBeenCalledExactlyOnceWith({ repo: 'qa/repo', path: 'skills/a', commit_sha: 'a'.repeat(40), files: ['SKILL.md', 'a.txt'], license: 'MIT', requirements: '', accept_review_risk: false, conflict_action: null });
    expect(h.state.mp.selected).toBe(selected); expect(h.b).toEqual(beforeB);
    expect(h.state.items).toEqual(beforeItems); expect(h.state.inst).toEqual(beforeInst);
  });

  it('pins the reviewed expected hash before queued update rather than adopting a later local edit', async () => {
    const h = fixture(); h.a.contentLoaded = true; h.a.localSkillUuid = 'qa-existing-a';
    h.state.items[0].uuid = 'qa-existing-a'; h.state.items[0].packageHash = 'reviewed-package-hash';
    const { cancel } = await pendingCancel(h); h.state.draft.key = h.a.key; h.state.draft.accepted = true;
    const write = vi.spyOn(tauriBackend, 'marketplaceUpdateSkill').mockRejectedValue({ code: 'PACKAGE_CHANGED', message: 'Preserve local edit' });
    await h.actions.mpDownload(h.a, true);
    h.actions.update(s => { s.items[0].packageHash = 'new-local-edit-hash'; });
    cancel.resolve(); await setImmediate();
    expect(write).toHaveBeenCalledExactlyOnceWith('qa-existing-a', 'a'.repeat(40), 'reviewed-package-hash', true);
    expect(h.state.items[0].packageHash).toBe('new-local-edit-hash');
  });

  it.each(['workspace', 'root', 'auth', 'session', 'inactive-discovery'] as const)('blocks update after successful detail and %s owner loss', async boundary => {
    const h = fixture(true); updateTarget(h);
    const write = vi.spyOn(tauriBackend, 'marketplaceUpdateSkill').mockRejectedValue({ message: 'Intercepted old update' });
    const saving = h.actions.mpDownload(h.a, true); h.requests[0].resolve(detail(h.a));
    queueMicrotask(() => {
      if (boundary === 'workspace') h.state.backendMeta!.workspaceUuid = 'other-workspace';
      if (boundary === 'root') h.state.library = '/qa/other';
      if (boundary === 'auth') h.state.githubConnection = { ...h.state.githubConnection, generation: 1 } as AppState['githubConnection'];
      if (boundary === 'session') h.state.mp.discoverySessionId = 'new-session';
      if (boundary === 'inactive-discovery') h.state.mp.discoveryActive = false;
      h.state.toast = 'Current context';
    });
    await saving; await setImmediate();
    expect(write).not.toHaveBeenCalled(); expect(h.state.toast).toBe('Current context');
  });

  it.each([false, true])('blocks cached action after provider cleanup (update=%s)', async update => {
    const h = fixture(); const stop = h.cleanup(); h.a.contentLoaded = true; h.a.localSkillUuid = 'qa-existing-a';
    const download = vi.spyOn(tauriBackend, 'marketplaceDownload').mockRejectedValue({ message: 'Intercepted cached download' });
    const change = vi.spyOn(tauriBackend, 'marketplaceUpdateSkill').mockRejectedValue({ message: 'Intercepted cached update' });
    stop(); const before = linked(h.state); await h.actions.mpDownload(h.a, update); await setImmediate();
    expect(download).not.toHaveBeenCalled(); expect(change).not.toHaveBeenCalled();
    expect(h.request).not.toHaveBeenCalled(); expect(linked(h.state)).toBe(before);
  });

  it.each(['workspace', 'root', 'auth', 'session', 'cleanup', 'dialog', 'update'] as const)('blocks a queued Marketplace write and releases its own progress after %s', async boundary => {
    const h = fixture(boundary === 'session'); const stop = h.cleanup(); h.a.contentLoaded = true;
    const { cancel, cancelRequest } = await pendingCancel(h);
    if (boundary === 'update') updateTarget(h);
    else h.a.localSkillUuid = 'qa-existing-a';
    const write = boundary === 'update'
      ? vi.spyOn(tauriBackend, 'marketplaceUpdateSkill').mockRejectedValue({ message: 'Intercepted queued update' })
      : vi.spyOn(tauriBackend, 'marketplaceDownload').mockRejectedValue({ message: 'Intercepted queued write' });
    const read = vi.spyOn(tauriBackend, 'appReadState').mockReturnValue(new Promise(() => {}));
    const saving = h.actions.mpDownload(h.a, boundary === 'update'); await saving;
    expect(cancelRequest).toHaveBeenCalledTimes(2); expect(h.state.modal).toBe('progress');
    if (boundary === 'workspace') h.state.backendMeta!.workspaceUuid = 'other-workspace';
    if (boundary === 'root') h.state.library = '/qa/other';
    if (boundary === 'auth' || boundary === 'dialog' || boundary === 'update') h.state.githubConnection = { ...h.state.githubConnection, generation: 1 } as AppState['githubConnection'];
    if (boundary === 'session') h.state.mp.discoverySessionId = 'new-session';
    if (boundary === 'cleanup') stop();
    if (boundary === 'dialog') h.actions.openModal('result', { title: 'Đang tải Skill', msg: 'New dialog' });
    const newerDraft = h.state.draft; const logs = [...h.state.logs]; h.state.toast = 'Current context';
    cancel.reject({ code: 'IPC_FAILED', message: 'Old cancel failure' }); await setImmediate();
    expect(write).not.toHaveBeenCalled(); expect(read).not.toHaveBeenCalled();
    expect(h.state.toast).toBe('Current context'); expect(h.state.logs).toEqual(logs);
    if (boundary === 'dialog') { expect(h.state.modal).toBe('result'); expect(h.state.draft).toBe(newerDraft); }
    else expect(h.state.modal).toBeNull();
    const next = vi.fn(async () => 'next valid operation');
    expect(await h.actions.runBackend(next, { refresh: false })).toBe('next valid operation');
    expect(next).toHaveBeenCalledOnce();
    console.log('RUNNER_EVIDENCE', JSON.stringify({ boundary, writes: write.mock.calls.length, reads: read.mock.calls.length, nextCalls: next.mock.calls.length }));
  });

  it('preserves the real cancel error and review flow when the action owner remains valid', async () => {
    const h = fixture(); h.a.contentLoaded = true; const { cancel } = await pendingCancel(h);
    const write = vi.spyOn(tauriBackend, 'marketplaceDownload').mockRejectedValue({ code: 'REVIEW_REQUIRED', message: 'Review' });
    await h.actions.mpDownload(h.a); cancel.reject({ code: 'IPC_FAILED', message: 'Retry cancel failed' }); await setImmediate();
    expect(h.state.logs.some(x => x.msg === 'Retry cancel failed')).toBe(true);
    expect(write).toHaveBeenCalledOnce(); expect(h.state.modal).toBe('mpReview'); expect(h.state.draft.snapshot?.key).toBe(h.a.key);
  });

  it('keeps a cached modal snapshot usable after its row leaves the current catalog', async () => {
    const h = fixture(); h.a.contentLoaded = true; const snapshot = { ...h.a, files: ['SKILL.md'] }; h.state.mp.catalog = [h.b];
    h.actions.openModal('mpDuplicate', { key: snapshot.key, accepted: true, conflictAction: 'keep_separate', snapshot });
    const write = vi.spyOn(tauriBackend, 'marketplaceDownload').mockRejectedValue({ code: 'REVIEW_REQUIRED', message: 'Review' });
    await h.actions.mpDownload(snapshot); await setImmediate();
    expect(h.request).not.toHaveBeenCalled();
    expect(write).toHaveBeenCalledExactlyOnceWith({ repo: 'qa/repo', path: 'skills/a', commit_sha: 'a'.repeat(40), files: ['SKILL.md'], license: 'MIT', requirements: '', accept_review_risk: true, conflict_action: 'keep_separate' });
  });

  it('keeps update UUID, pinned commit, expected hash and consent while viewing B', async () => {
    const h = fixture(); h.a.contentLoaded = true; h.a.localSkillUuid = 'qa-existing-a';
    h.state.items[0].uuid = 'qa-existing-a'; h.state.items[0].packageHash = 'old-package-hash';
    h.actions.openModal('mpUpdate', { key: h.a.key, accepted: true, snapshot: h.a });
    h.state.mp.selected = h.b.key; const before = linked(h.state);
    const write = vi.spyOn(tauriBackend, 'marketplaceUpdateSkill').mockRejectedValue({ code: 'REVIEW_REQUIRED', message: 'Review' });
    await h.actions.mpDownload(h.a, true); await setImmediate();
    expect(write).toHaveBeenCalledExactlyOnceWith('qa-existing-a', 'a'.repeat(40), 'old-package-hash', true);
    expect(h.state.mp.selected).toBe(h.b.key); expect(h.request).not.toHaveBeenCalled();
    expect(JSON.parse(linked(h.state)).items).toEqual(JSON.parse(before).items);
  });
});

describe('Marketplace detail request lifecycle', () => {
  it.each(['root-swap', 'provider-cleanup'] as const)('does not dispatch a download if %s occurs after detail application but before consumer continuation', async boundary => {
    const h = fixture(); const stop = h.cleanup(); const dispatches: unknown[] = [];
    vi.spyOn(tauriBackend, 'marketplaceDownload').mockImplementation(async args => {
      dispatches.push({ root: h.state.library, workspace: h.state.backendMeta?.workspaceUuid, args });
      throw { code: 'CANCELLED', message: 'QA intercepted write' };
    });
    const saving = h.actions.mpDownload(h.a); h.requests[0].resolve(detail(h.a));
    queueMicrotask(() => {
      expect(h.a.contentLoaded).toBe(true);
      if (boundary === 'root-swap') { h.state.library = '/qa/new-library'; h.state.backendMeta!.workspaceUuid = 'new-workspace'; }
      else stop();
    });
    await saving; await setImmediate();
    console.log('HANDOFF_EVIDENCE', JSON.stringify({ boundary, dispatches }));
    expect(dispatches).toEqual([]);
  });
  it.each(['REVISION_MISMATCH', 'RATE_LIMITED', 'GITHUB_OFFLINE'])('ends loading and keeps %s visible after the toast clears', async code => {
    const h = fixture(); const before = linked(h.state); const logs = [...h.state.logs];
    h.actions.mpOpen(h.a); expect(h.pane()).toContain('Đang nạp nội dung');
    h.requests[0].reject({ code, message: `QA ${code}` }); await setImmediate();
    h.state.toast = '';
    for (const section of ['content', 'files'] as const) {
      const html = h.pane(section);
      expect(html).not.toContain('Đang nạp'); expect(html).toContain(`QA ${code}`);
    }
    expect(h.a.contentLoaded).toBe(false); expect(h.request).toHaveBeenCalledTimes(1);
    expect(linked(h.state)).toBe(before);
    expect(h.state.logs).toEqual([...logs, { title: 'Hoạt động', msg: `QA ${code}` }]);
  });
  it('does not pretend a never-requested summary is loading', () => {
    const h = fixture(); h.state.mp.selected = h.a.key;
    expect(h.pane()).not.toContain('Đang nạp'); expect(h.pane('files')).not.toContain('Đang nạp');
    expect(h.request).not.toHaveBeenCalled();
  });
  it('preserves a terminal error across replacement rows from the same readback', async () => {
    const h = fixture(); h.actions.mpOpen(h.a);
    h.requests[0].reject({ code: 'GITHUB_OFFLINE', message: 'QA offline' }); await setImmediate();
    readback(h); h.state.toast = '';
    expect(h.state.mp.catalog[0]).not.toBe(h.a);
    expect(h.pane()).toContain('QA offline'); expect(h.pane()).not.toContain('Đang nạp');
    expect(h.request).toHaveBeenCalledTimes(1);
  });
  it('ends the old revision immediately on readback without fetching the new revision', async () => {
    const h = fixture(); h.actions.mpOpen(h.a); readback(h, 'c'.repeat(40));
    expect(h.pane()).not.toContain('Đang nạp'); expect(h.pane()).toContain('đã thay đổi');
    expect(h.request).toHaveBeenCalledTimes(1); h.state.toast = '';
    h.requests[0].reject({ code: 'REVISION_MISMATCH', message: 'Stale old revision' }); await setImmediate();
    expect(h.pane()).not.toContain('Stale old revision'); expect(h.state.toast).toBe('');
    h.actions.mpClose(); h.actions.mpOpen(h.state.mp.catalog[0]);
    expect(h.request).toHaveBeenCalledTimes(2); expect(h.request.mock.calls[1][1]).toBe('c'.repeat(40));
    h.requests[1].resolve(detail(h.state.mp.catalog[0])); await setImmediate();
    expect(h.pane()).toContain('Verified body A'); expect(h.pane('files')).toContain('data.txt');
  });
  it.each([false, true])('shares pending A → B → A requests (discovery=%s)', async discovery => {
    const h = fixture(discovery); h.actions.mpOpen(h.a); h.actions.mpOpen(h.b); h.actions.mpOpen(h.a);
    expect(h.request).toHaveBeenCalledTimes(2);
    h.requests[1].reject({ code: 'GITHUB_OFFLINE', message: 'Late B failure' }); await setImmediate();
    expect(h.state.toast).toBe(''); expect(h.pane()).toContain('Đang nạp');
    h.requests[0].resolve(detail(h.a)); await setImmediate();
    expect(h.pane()).toContain('Verified body A'); expect(h.pane()).not.toContain('Đang nạp');
  });
  it('reopens pending work once, retries settled failure once, and reuses cached content', async () => {
    const h = fixture(); h.actions.mpOpen(h.a); h.actions.mpClose(); h.actions.mpOpen(h.a);
    expect(h.request).toHaveBeenCalledTimes(1);
    h.requests[0].reject({ code: 'GITHUB_OFFLINE', message: 'QA offline' }); await setImmediate();
    h.actions.mpClose(); h.actions.mpOpen(h.a); expect(h.request).toHaveBeenCalledTimes(2);
    expect(h.pane()).toContain('Đang nạp');
    h.requests[1].resolve(detail(h.a)); await setImmediate();
    h.actions.mpClose(); h.actions.mpOpen(h.a);
    expect(h.request).toHaveBeenCalledTimes(2); expect(h.pane()).toContain('Verified body A');
  });
  it.each(['workspace', 'root', 'auth', 'session', 'close'] as const)('ignores an old error after %s changes', async boundary => {
    const h = fixture(true); const before = linked(h.state); h.actions.mpOpen(h.a);
    if (boundary === 'workspace') h.state.backendMeta!.workspaceUuid = 'new-workspace';
    if (boundary === 'root') h.state.library = '/qa/other';
    if (boundary === 'auth') h.state.githubConnection = { ...h.state.githubConnection, generation: 1 } as AppState['githubConnection'];
    if (boundary === 'session') h.state.mp.discoverySessionId = 'new-session';
    if (boundary === 'close') h.actions.mpClose();
    h.state.toast = ''; const current = linked(h.state);
    h.requests[0].reject({ code: 'GITHUB_OFFLINE', message: 'Stale failure' }); await setImmediate();
    expect(h.state.toast).toBe(''); expect(linked(h.state)).toBe(current);
    if (boundary === 'close') expect(current).toBe(before);
    else expect(h.pane()).not.toContain('Đang nạp');
  });
  it('keeps pending UI through a same-revision readback and fills the replacement row', async () => {
    const h = fixture(); h.actions.mpOpen(h.a); readback(h);
    expect(h.pane()).toContain('Đang nạp'); h.requests[0].resolve(detail(h.a)); await setImmediate();
    expect(h.pane()).toContain('Verified body A'); expect(h.state.mp.catalog[0].contentLoaded).toBe(true);
  });
  it('loads a catalog entry opened from Library while discovery contains another entry', async () => {
    const h = fixture(); Object.assign(h.state.mp, { discoveryActive: true,
      discovery: [{ ...h.b, entryId: 'discovery:b' }], discoverySessionId: 'qa-session' });
    h.actions.mpOpen(mpGet(h.state, h.a.key)!); expect(h.pane()).toContain('Đang nạp');
    readback(h); expect(h.state.mp.selected).toBe(h.a.key); expect(h.pane()).toContain('Đang nạp');
    h.requests[0].reject({ code: 'GITHUB_OFFLINE', message: 'QA catalog offline' }); await setImmediate();
    readback(h); expect(h.pane()).toContain('QA catalog offline'); expect(h.pane()).not.toContain('Đang nạp');
  });
  it('reports a shared detail/download failure once', async () => {
    const h = fixture(); const logs = [...h.state.logs]; h.actions.mpOpen(h.a);
    const saving = h.actions.mpDownload(h.a); expect(h.request).toHaveBeenCalledTimes(1);
    h.requests[0].reject({ code: 'GITHUB_OFFLINE', message: 'QA shared offline' }); await saving; await setImmediate();
    expect(h.pane()).toContain('QA shared offline'); expect(h.state.toast).toBe('QA shared offline');
    expect(h.state.logs).toEqual([...logs, { title: 'Hoạt động', msg: 'QA shared offline' }]);
  });
  it.each(['workspace', 'root', 'auth', 'session', 'revision'] as const)('does not notify a stale shared download after %s changes', async boundary => {
    const h = fixture(boundary === 'session'); h.actions.mpOpen(h.a); const saving = h.actions.mpDownload(h.a);
    if (boundary === 'workspace') h.state.backendMeta!.workspaceUuid = 'new-workspace';
    if (boundary === 'root') h.state.library = '/qa/other';
    if (boundary === 'auth') h.state.githubConnection = { ...h.state.githubConnection, generation: 1 } as AppState['githubConnection'];
    if (boundary === 'session') h.state.mp.discoverySessionId = 'new-session';
    if (boundary === 'revision') readback(h, 'c'.repeat(40));
    h.state.toast = 'Current notification'; const logs = [...h.state.logs];
    h.requests[0].reject({ code: 'GITHUB_OFFLINE', message: 'Stale download failure' }); await saving; await setImmediate();
    expect(h.state.toast).toBe('Current notification'); expect(h.state.logs).toEqual(logs);
  });
  it('still reports an independent download failure while B is selected', async () => {
    const h = fixture(); const saving = h.actions.mpDownload(h.a); h.actions.mpOpen(h.b);
    h.requests[0].reject({ code: 'GITHUB_OFFLINE', message: 'Download A offline' }); await saving;
    expect(h.state.toast).toBe('Download A offline'); expect(h.pane()).toContain('Đang nạp');
    h.requests[1].resolve(detail(h.b)); await setImmediate(); expect(h.pane()).toContain('Verified body B');
  });
  it('keeps the terminal pane state without sending a detail toast to another page', async () => {
    const h = fixture(); h.actions.mpOpen(h.a); h.actions.nav('library'); const logs = [...h.state.logs];
    h.requests[0].reject({ code: 'GITHUB_OFFLINE', message: 'Hidden pane offline' }); await setImmediate();
    expect(h.state.toast).toBe(''); expect(h.state.logs).toEqual(logs);
    h.actions.nav('marketplace'); expect(h.pane()).toContain('Hidden pane offline');
  });
});
