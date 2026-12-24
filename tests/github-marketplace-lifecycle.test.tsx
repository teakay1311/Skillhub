import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterAll, afterEach, beforeEach, expect, it, vi } from 'vitest';
import { writeFileSync } from 'node:fs';

// Exercise every recorded effect, its dependencies and cleanup, without a DOM dependency.
const hooks = vi.hoisted(() => ({ scope: '', cursor: 0, units: {} as Record<string, {
  slots: any[]; pending: Array<() => void>; dirty: boolean;
}> }));
vi.mock('react', async original => {
  const actual = await original<typeof import('react')>();
  const next = () => { const unit = hooks.units[hooks.scope]; const id = hooks.cursor++; return { unit, id, old: unit.slots[id] }; };
  const same = (a?: unknown[], b?: unknown[]) => a && b && a.length === b.length && a.every((value, i) => Object.is(value, b[i]));
  return { ...actual,
    useRef: (initial: unknown) => { if (!hooks.scope) return actual.useRef(initial); const {unit, id, old} = next(); return old ?? (unit.slots[id] = {current: initial}); },
    useState: (initial: unknown) => {
      if (!hooks.scope) return actual.useState(initial);
      const {unit, id, old} = next();
      const slot = old ?? (unit.slots[id] = {value: typeof initial === 'function' ? initial() : initial});
      slot.set ??= (value: any) => { const updated = typeof value === 'function' ? value(slot.value) : value; if (!Object.is(updated, slot.value)) { slot.value = updated; unit.dirty = true; } };
      return [slot.value, slot.set];
    },
    useCallback: (fn: unknown, deps?: unknown[]) => {
      if (!hooks.scope) return fn;
      const {unit, id, old} = next(); if (old && same(old.deps, deps)) return old.fn;
      unit.slots[id] = {fn, deps}; return fn;
    },
    useEffect: (fn: () => unknown, deps?: unknown[]) => {
      if (!hooks.scope) return;
      const {unit, id, old} = next(); if (old && same(old.deps, deps)) return;
      const slot = {deps, cleanup: undefined as unknown}; unit.slots[id] = slot;
      unit.pending.push(() => { if (typeof old?.cleanup === 'function') old.cleanup(); slot.cleanup = fn(); });
    },
  };
});
vi.mock('@tauri-apps/api/webview', () => ({getCurrentWebview: () => ({onDragDropEvent: async () => () => {}})}));
import * as Context from '../src/state/AppContext';
import { AppProvider, type AppActions } from '../src/state/AppContext';
import { MarketplacePage } from '../src/components/pages/MarketplacePage';
import { GitHubConnectionSettings } from '../src/components/pages/GitHubConnectionSettings';
import { refreshMarketplaceCatalog } from '../src/services/tauri/catalogService';
import { tauriBackend, type AppBootstrapDto, type GitHubConnectionStatus } from '../src/services/tauri/tauriBackend';

const results: Array<{case: string; [key: string]: unknown}> = [];
const linkedSnapshots: Array<{stage: string; data: unknown}> = [];
const packages = new Map([['a'.repeat(64), {skillMd: 'Saved QA body', files: ['SKILL.md']}]]);
function evidence(name: string, values: Record<string, unknown>) { results.push({case: name, ...values}); console.log('F1_F2_QA', JSON.stringify(results.at(-1))); }
const auth = (state = 'connected', generation = 1, message?: string): GitHubConnectionStatus => ({configured: true, state, generation, subject: 42, message});
function deferred<T>() { let resolve!: (value: T) => void, reject!: (error: unknown) => void; const promise = new Promise<T>((a, b) => {resolve = a; reject = b;}); return {promise, resolve, reject}; }
function fixture(status = auth(), root = '/qa/f1-f2'): AppBootstrapDto {
  return {
    workspace_uuid: root, storage_root: root, lang: 'vi', watch_enabled: false,
    groups: [{group_uuid: 'group-qa', name: 'QA Group', sort_order: 1, is_system: false, revision: 7, count: 1}],
    skills: [{skill_uuid: 'skill-qa', display_name: 'QA Skill', description: 'Keep linked data', group_uuid: 'group-qa', group_name: 'QA Group', slug: 'qa-skill', package_hash: 'a'.repeat(64), byte_size: 14, file_count: 1, files: ['SKILL.md'], skill_md: 'Saved QA body', revision: 4, state: 'active', installed_agents: ['QA Agent'], status: 'ok', safety_status: 'valid', created_at: 'qa', updated_at: 'qa'}],
    agents: [{agent_uuid: 'agent-qa', adapter_key: 'qa', display_name: 'QA Agent', global_root: '/qa/agent/skills', is_custom: true, detected: true, ready: true, supports_project: false, installed_count: 1}],
    installations: [{physical_key: 'physical-qa', canonical_path: '/qa/agent/skills/qa-skill', owner_skill_uuid: 'skill-qa', owner_snapshot_name: 'QA Skill', agent_uuid: 'agent-qa', agent_name: 'QA Agent', scope: 'Global', project_path: '', ownership: 'managed', presence: 'present', integrity: 'same', safety: 'valid', availability: 'available', observed_hash: 'a'.repeat(64), status: 'ok'}],
    trash: [], scan_roots: [], catalog_entries: [],
    catalog_repos: [{repo_id: 'repo-qa', repo: 'qa/catalog', enabled: true, state: 'ready', count: 1, needs_live_index: false, next_refresh_at: new Date(Date.now() - 60_000).toISOString()}],
    sync_connection: {connected: false, name: '', folder_path: '', state: 'disconnected', status: '', auto_sync: false, paused: false, device_uuid: 'device-qa', device_name: 'QA', dataset_epoch: 1, remote_skill_count: 0, conflict_backup_count: 0, needs_first_setup: false, workspace_switched_store: false},
    device_profiles: [], conflict_backups: [], logs: [], capabilities: {}, github_connection: status,
  };
}

let dispose: (() => void) | undefined;
beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(new Date('2026-12-21T00:00:00Z')); hooks.scope = ''; hooks.cursor = 0; hooks.units = {}; });
afterEach(() => { dispose?.(); dispose = undefined; vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers(); hooks.scope = ''; hooks.units = {}; });
afterAll(() => {
  if (!process.env.SKILLHUB_F1_F2_QA) return;
  writeFileSync(`${process.env.SKILLHUB_F1_F2_QA}/lifecycle-evidence.json`, JSON.stringify(results, null, 2));
  writeFileSync(`${process.env.SKILLHUB_F1_F2_QA}/linked-data-before-after.json`, JSON.stringify(linkedSnapshots, null, 2));
});

async function setup(initial = fixture(), mount = true, bootstrapStatusError = false) {
  let app!: AppActions, mounted = false, stopped = false, payload = initial, native = initial.github_connection!;
  let handlers!: Parameters<typeof tauriBackend.subscribeEvents>[0];
  const listeners = new Map<string, Set<() => void>>();
  const timers = new Map<number, {callback: () => void; native: ReturnType<typeof setTimeout>}>();
  const callbacks: Array<() => void> = []; let nextTimer = 1;
  const timerEvents: Array<{id: number; scheduledAt: number; delay: number; firedAt?: number; cancelledAt?: number}> = [];
  vi.stubGlobal('window', {__TAURI_INTERNALS__: {}, location: {search: ''},
    setTimeout: (callback: () => void, delay: number) => {
      const id = nextTimer++, event = {id, scheduledAt: Date.now(), delay, firedAt: undefined as number | undefined, cancelledAt: undefined as number | undefined};
      timerEvents.push(event);
      const dispatch = () => {event.firedAt = Date.now(); timers.delete(id); callback();};
      callbacks.push(dispatch); const native = setTimeout(dispatch, delay); timers.set(id, {callback: dispatch, native}); return id;
    },
    clearTimeout: (id: number) => { const timer = timers.get(id); if (timer) {clearTimeout(timer.native); timerEvents.find(event => event.id === id)!.cancelledAt = Date.now();} timers.delete(id); },
    addEventListener: (name: string, fn: () => void) => { if (!listeners.has(name)) listeners.set(name, new Set()); listeners.get(name)!.add(fn); },
    removeEventListener: (name: string, fn: () => void) => listeners.get(name)?.delete(fn),
  });
  vi.stubGlobal('document', {getElementById: () => null, activeElement: null, addEventListener: () => {}, removeEventListener: () => {}});
  const status = vi.spyOn(tauriBackend, 'githubConnectionStatus').mockImplementation(async () => native);
  if (bootstrapStatusError) status.mockRejectedValueOnce(new Error('Temporary status IPC failure'));
  const reads = vi.spyOn(tauriBackend, 'appReadState').mockImplementation(async (_sections, id) => ({request_id: id, dataset_generation: 1, workspace_uuid: payload.workspace_uuid, storage_root: payload.storage_root, data: payload}));
  const network = vi.spyOn(tauriBackend, 'marketplaceRefreshIndex').mockResolvedValue([]);
  vi.spyOn(tauriBackend, 'subscribeEvents').mockImplementation(async next => {handlers = next; return [];});
  vi.spyOn(Context, 'useApp').mockImplementation(() => ({...app, state: app.getRawState()}));
  function Capture() { app = React.useContext(Context.AppContext)!; return null; }
  const render = (name: string, node: React.ReactNode) => {
    hooks.units[name] ??= {slots: [], pending: [], dirty: true}; hooks.units[name].dirty = false;
    hooks.scope = name; hooks.cursor = 0; renderToStaticMarkup(node); hooks.scope = '';
  };
  const cleanup = (name: string) => { const unit = hooks.units[name]; if (!unit) return; for (const slot of unit.slots) if (typeof slot?.cleanup === 'function') {slot.cleanup(); slot.cleanup = undefined;} delete hooks.units[name]; };
  const flush = async () => {
    let stable = 0;
    for (let i = 0; i < 100; i++) {
      const parent = !hooks.units.provider || hooks.units.provider.dirty;
      if (!stopped && parent) render('provider', <AppProvider><Capture/></AppProvider>);
      if (mounted && (parent || !hooks.units.marketplace || hooks.units.marketplace.dirty)) render('marketplace', <MarketplacePage/>);
      for (const unit of Object.values(hooks.units)) { const pending = unit.pending.splice(0); for (const effect of pending) effect(); }
      await Promise.resolve(); await Promise.resolve();
      if (Object.values(hooks.units).some(unit => unit.dirty || unit.pending.length)) stable = 0;
      else if (++stable === 12) return;
    }
    throw new Error('Provider/page effects did not settle in 100 flushes');
  };
  const stopPage = () => { mounted = false; cleanup('marketplace'); };
  const stop = () => { stopPage(); stopped = true; cleanup('provider'); };
  dispose = stop;
  await flush(); await vi.dynamicImportSettled(); await flush(); expect(handlers).toBeDefined();
  const raw = app.getRawState(); raw.editor = {id: raw.items[0].id, skillUuid: 'skill-qa', mode: 'edit', text: 'Unsaved linked draft', baseHash: 'a'.repeat(64)};
  if (mount) { mounted = true; await flush(); }
  return {
    get app() {return app;}, get payload() {return payload;}, set payload(value: AppBootstrapDto) {payload = value;},
    get native() {return native;}, set native(value: GitHubConnectionStatus) {native = value;},
    reads, status, network, flush, handlers, callbacks, timers, listeners, timerEvents,
    async dispatchTimer(id: number) {const timer = timers.get(id); expect(timer).toBeDefined(); clearTimeout(timer!.native); timer!.callback(); await flush();},
    async mount() {mounted = true; await flush();}, stopPage, stop,
    async renderPage() {hooks.units.marketplace.dirty = true; await flush();},
    async online() {for (const fn of [...(listeners.get('online') ?? [])]) fn(); await flush();},
    settings() {return renderToStaticMarkup(<GitHubConnectionSettings/>);},
  };
}

it.each([undefined, 'future', 'removed', 'expired'])('F1 full lifecycle: auth and quota projection across renders do not refresh (%s)', async variant => {
  const h = await setup(); expect(h.network).toHaveBeenCalledTimes(1); const before = h.app.catalogScheduleRevision;
  h.native = auth('reconnect', 2); h.payload = {...h.payload, github_connection: h.native};
  await h.app.refreshGitHubStatus(); await h.flush();
  const deadline = variant === 'future' ? new Date(Date.now() + 60_000).toISOString() : variant === 'removed' ? undefined : new Date(Date.now() - 120_000).toISOString();
  if (variant) h.payload = {...h.payload, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: deadline}]};
  // Simulate a second projection read belonging to the same native session, through an auth cancellation readback.
  const ref = {get current() {return h.app.getRawState();}};
  const request = h.network.mockRejectedValueOnce({code: 'CANCELLED', message: 'auth fence'});
  await refreshMarketplaceCatalog(ref, cause => (h.app.refreshFromBackend as any)(true, ['catalog'], cause), () => {}, () => {}, true);
  await h.flush();
  expect(request).toHaveBeenCalledTimes(2); expect(h.app.catalogScheduleRevision).toBe(before);
  expect(h.app.getRawState().githubConnection?.generation).toBe(2);
  evidence(`auth-projection-${variant ?? 'same'}`, {initial: 1, explicitCancelledCommand: 1, extraAutomaticRefresh: request.mock.calls.length - 2, eligibleRevisionDelta: h.app.catalogScheduleRevision - before});
});

it('F1 an independent overdue schedule still refreshes once; absorbed auth data is not replayed', async () => {
  const h = await setup(); h.native = auth('reconnect', 2); h.payload = {...h.payload, github_connection: h.native};
  await h.app.refreshFromBackend(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1);
  await h.app.refreshFromBackend(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1);
  h.payload = {...h.payload, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: new Date(Date.now() - 120_000).toISOString()}]};
  await h.app.refreshFromBackend(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(2);
  expect(h.network.mock.calls[1][1]).toBe('auto');
  evidence('independent-overdue', {afterAuth: 1, afterIdenticalRead: 1, afterIndependentDeadline: 2});
});

it.each(['auth-first', 'independent-first'])('F1 queued mixed causes retain the independent trigger exactly once (%s)', async order => {
  const h = await setup(), pending = deferred<GitHubConnectionStatus>(); h.status.mockReturnValueOnce(pending.promise).mockImplementation(async () => h.native);
  h.native = auth('reconnect', 2); h.payload = {...h.payload, github_connection: h.native, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: new Date(Date.now() - 120_000).toISOString()}]};
  let read: Promise<void> | undefined;
  if (order === 'auth-first') {read = h.app.refreshFromBackend(); await h.flush(); h.handlers.onLibraryChanged?.();}
  else {h.handlers.onLibraryChanged?.(); await h.flush(); read = h.app.refreshFromBackend();}
  pending.resolve(h.native); await read; await h.flush(); expect(h.network).toHaveBeenCalledTimes(2);
  const before = h.app.catalogScheduleRevision;
  h.native = auth('anonymous', 3); h.payload = {...h.payload, github_connection: h.native, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: undefined}]};
  await h.app.refreshFromBackend(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(2); expect(h.app.catalogScheduleRevision).toBe(before);
  evidence(`mixed-${order}`, {initial: 1, afterMixed: 2, afterNextAuthOnly: 2});
});

it.each(['CANCELLED', 'GITHUB_RECONNECT'])('F1 native %s readback keeps auth provenance and result semantics', async code => {
  const h = await setup(), ref = {get current() {return h.app.getRawState();}};
  h.native = auth('reconnect', 2); h.payload = {...h.payload, github_connection: h.native, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: undefined}]};
  h.network.mockRejectedValueOnce({code, message: 'native auth invalidated'});
  const result = await refreshMarketplaceCatalog(ref, cause => (h.app.refreshFromBackend as any)(true, ['catalog'], cause), () => {}, () => {}, true);
  await h.flush(); expect(h.network).toHaveBeenCalledTimes(2); expect(result).toBe(code === 'CANCELLED' ? 'skipped' : 'failed');
  evidence(`native-${code}`, {result, totalIncludingExplicitCommand: 2, extraAutomaticRefresh: 0});
});

it('F1 mount, config, online and manual retain their distinct triggers and single-flight', async () => {
  const h = await setup(); expect(h.network).toHaveBeenCalledTimes(1);
  await h.app.refreshFromBackend(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1);
  await vi.advanceTimersByTimeAsync(5 * 60_000); await h.online(); expect(h.network).toHaveBeenCalledTimes(2);
  h.payload = {...h.payload, catalog_repos: [{...h.payload.catalog_repos[0], repo_id: 'another', repo: 'qa/another'}]};
  h.handlers.onLibraryChanged?.(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(3);
  const task = deferred<any>(); h.network.mockReturnValueOnce(task.promise); h.app.mpRefresh(); h.app.mpRefresh(); h.app.mpEnsureCatalog();
  expect(h.network).toHaveBeenCalledTimes(4); task.resolve([]); await h.flush(); expect(h.network.mock.calls[3][1]).toBe('manual');
  evidence('independent-triggers', {mount: 1, online: 1, config: 1, simultaneousManualAndAutoJobs: 1});
});

it.each(['future', 'disabled', 'quota', 'throttle'])('F1 auto gate stays blocked for %s', async gate => {
  const data = fixture(); if (gate === 'disabled') data.catalog_repos[0].enabled = false;
  if (gate === 'future' || gate === 'quota') data.catalog_repos[0].next_refresh_at = new Date(Date.now() + 60_000).toISOString();
  if (gate === 'quota') data.catalog_repos[0].last_error_code = 'RATE_LIMITED';
  const h = await setup(data); const count = gate === 'throttle' ? 1 : 0; expect(h.network).toHaveBeenCalledTimes(count);
  await h.online(); h.app.mpEnsureCatalog(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(count);
  if (gate === 'future') {h.app.mpRefresh(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1); expect(h.network.mock.calls[0][1]).toBe('manual');}
  evidence(`gate-${gate}`, {autoCallsBeforeAndAfterDuplicateTrigger: count, manualFutureCalls: gate === 'future' ? 1 : undefined});
});

it.each(['on-time', 'late'])('F1 an armed deadline refreshes exactly once when %s', async mode => {
  const data = fixture(); data.catalog_repos[0].next_refresh_at = new Date(Date.now() + 10_000).toISOString();
  const h = await setup(data); expect(h.network).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(9_999); await h.flush(); expect(h.network).not.toHaveBeenCalled();
  if (mode === 'late') vi.setSystemTime(new Date(Date.now() + 30_000));
  await vi.advanceTimersByTimeAsync(100); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1);
  evidence(`deadline-${mode}`, {beforeDeadline: 0, afterDeadline: 1});
});

it('F1 deadline replacement/removal and unmount cancel every stale timer/listener', async () => {
  const data = fixture(); data.catalog_repos[0].next_refresh_at = new Date(Date.now() + 10_000).toISOString();
  const h = await setup(data), oldCallback = h.callbacks.at(-1)!;
  h.payload = {...h.payload, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: new Date(Date.now() + 20_000).toISOString()}]};
  await h.app.refreshFromBackend(); await h.flush(); await vi.advanceTimersByTimeAsync(10_100); await h.flush(); expect(h.network).not.toHaveBeenCalled();
  oldCallback(); await h.flush(); expect(h.network).not.toHaveBeenCalled();
  h.native = auth('reconnect', 2); h.payload = {...h.payload, github_connection: h.native, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: undefined}]};
  await h.app.refreshFromBackend(); await h.flush(); await vi.advanceTimersByTimeAsync(30_000); await h.flush(); expect(h.network).not.toHaveBeenCalled();
  const online = [...(h.listeners.get('online') ?? [])][0]; h.stop(); online(); for (const cb of h.callbacks) cb(); await h.flush();
  expect(h.network).not.toHaveBeenCalled(); expect(h.timers.size).toBe(0); expect(h.listeners.get('online')?.size).toBe(0);
  evidence('cleanup', {staleCallbacksStartedRequests: 0, activeTimers: h.timers.size, onlineListeners: h.listeners.get('online')?.size});
});

it('F1 old job completion cannot clear the new job refreshing state after auth changes', async () => {
  const h = await setup(), old = deferred<any>(), fresh = deferred<any>(); h.network.mockReturnValueOnce(old.promise).mockReturnValueOnce(fresh.promise);
  h.app.mpRefresh(); h.native = auth('reconnect', 2); h.payload = {...h.payload, github_connection: h.native};
  await h.app.refreshFromBackend(); await h.flush(); h.app.mpRefresh(); expect(h.app.getRawState().mp.refreshing).toBe(true);
  old.resolve([]); await h.flush(); expect(h.app.getRawState().mp.refreshing).toBe(true);
  fresh.resolve([]); await h.flush(); expect(h.app.getRawState().mp.refreshing).toBe(false);
  evidence('old-job', {totalIncludingTwoExplicitCommands: h.network.mock.calls.length, oldJobCannotFinishNew: true});
});

it('F1 an older auth hint does not suppress an independent new schedule', async () => {
  const h = await setup(fixture(auth('connected', 3)));
  h.payload = {...h.payload, github_connection: auth('connected', 2), catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: new Date(Date.now() - 120_000).toISOString()}]};
  await vi.advanceTimersByTimeAsync(5 * 60_000); h.status.mockClear();
  await h.app.refreshFromBackend(); await h.flush();
  expect(h.status).not.toHaveBeenCalled(); expect(h.network).toHaveBeenCalledTimes(2); expect(h.app.getRawState().githubConnection?.generation).toBe(3);
});

it('F1 deferred independent event survives a write and does not leak into a later auth-only read', async () => {
  const h = await setup(), task = deferred<void>();
  const operation = h.app.runBackend(() => task.promise);
  h.handlers.onLibraryChanged?.();
  h.native = auth('reconnect', 2); h.payload = {...h.payload, github_connection: h.native, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: undefined}]};
  task.resolve(); await operation; await h.flush(); expect(h.network).toHaveBeenCalledTimes(2);
  h.native = auth('anonymous', 3); h.payload = {...h.payload, github_connection: h.native, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: new Date(Date.now() - 120_000).toISOString()}]};
  await h.app.refreshFromBackend(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(2);
  evidence('deferred-event', {afterWriteWithAuth: 2, afterNextAuthOnly: 2});
});

it('F1 Library swap cleans old deadlines and listeners while the new Library mount remains usable', async () => {
  const first = fixture(); first.catalog_repos[0].next_refresh_at = new Date(Date.now() + 10_000).toISOString();
  const h = await setup(first), timer = h.callbacks.at(-1)!, online = [...h.listeners.get('online')!][0];
  const state = h.app.getRawState(); state.library = '/qa/new-library'; state.backendMeta = {...state.backendMeta!, workspaceUuid: '/qa/new-library'};
  h.payload = fixture(h.native, '/qa/new-library'); await h.app.refreshFromBackend(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1);
  timer(); online(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1);
  expect(h.app.getRawState().library).toBe('/qa/new-library');
  h.stop(); expect(h.timers.size).toBe(0); expect(h.listeners.get('online')?.size).toBe(0);
  evidence('library-swap', {newLibraryRefresh: 1, oldCallbacksRefresh: 0, remainingTimers: 0, remainingOnlineListeners: 0});
});

it('F1 an independent event from the previous Library cannot authorize a new Library auth projection', async () => {
  const data = fixture(); data.catalog_repos[0].next_refresh_at = new Date(Date.now() + 60_000).toISOString();
  const h = await setup(data), pending = deferred<GitHubConnectionStatus>(), revision = h.app.catalogScheduleRevision;
  h.native = auth('reconnect', 2); h.payload = {...h.payload, github_connection: h.native}; h.status.mockReturnValueOnce(pending.promise);
  const read = h.app.refreshFromBackend(); await h.flush(); h.handlers.onLibraryChanged?.();
  const state = h.app.getRawState(); state.library = '/qa/new-owner'; state.backendMeta = {...state.backendMeta!, workspaceUuid: '/qa/new-owner'};
  h.payload = fixture(h.native, '/qa/new-owner'); const queued = h.app.refreshFromBackend();
  pending.resolve(h.native); await read; await queued; await h.flush();
  expect(h.app.catalogScheduleRevision).toBe(revision); expect(h.network).toHaveBeenCalledTimes(1);
  evidence('old-owner-cause', {oldIndependentEventReused: false, legitimateNewLibraryMount: 1});
});

it('F1 a replaced future deadline fires at its new time and not at the old time', async () => {
  const data = fixture(); data.catalog_repos[0].next_refresh_at = new Date(Date.now() + 10_000).toISOString();
  const h = await setup(data); h.payload = {...h.payload, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: new Date(Date.now() + 20_000).toISOString()}]};
  await h.app.refreshFromBackend(); await h.flush(); await vi.advanceTimersByTimeAsync(10_100); await h.flush(); expect(h.network).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(10_000); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1);
  evidence('rearmed-deadline', {atOldDeadline: 0, atNewDeadline: 1});
});

it('F2 a fresh same-generation status resolves the old hint without hiding the native reason', async () => {
  const h = await setup(fixture(auth('reconnect', 2, 'Native denied QA request')), false);
  h.payload = {...h.payload, github_connection: auth('connecting', 2)}; h.status.mockClear(); h.reads.mockClear();
  h.app.getRawState().mp.discoveryActive = true; h.app.getRawState().mp.discoverySessionId = 'preserve';
  await h.app.refreshFromBackend(); await h.flush();
  expect(h.status).toHaveBeenCalledTimes(1); expect(h.reads).toHaveBeenCalledTimes(1); expect(h.network).not.toHaveBeenCalled();
  expect(h.app.githubActivity.message).toBe(''); expect(h.settings()).toContain('Native denied QA request'); expect(h.app.getRawState().mp.discoverySessionId).toBe('preserve');
  evidence('same-generation', {statusReads: 1, dataReads: 1, networkRefresh: 0, nativeReasonVisible: true});
});

it.each(['lower', 'failure'])('F2 checking and a final %s response keep the previous read error', async kind => {
  const h = await setup(fixture(auth('connected', 3)), false); h.status.mockRejectedValueOnce(new Error('Previous IPC failure'));
  await h.app.refreshGitHubStatus(); await h.flush(); const pending = deferred<GitHubConnectionStatus>(); h.status.mockReturnValueOnce(pending.promise);
  const read = h.app.refreshGitHubStatus(); await h.flush(); expect(h.app.githubActivity.message).toBe('Previous IPC failure'); expect(h.app.githubActivity.checking).toBe(true);
  if (kind === 'lower') pending.resolve(auth('anonymous', 2)); else pending.reject(new Error('New IPC failure'));
  await read; await h.flush(); expect(h.app.githubActivity.message).toBe(kind === 'lower' ? 'Previous IPC failure' : 'New IPC failure');
  h.status.mockResolvedValue(h.native); await h.app.refreshGitHubStatus(); await h.flush(); expect(h.app.githubActivity.message).toBe('');
  evidence(`read-error-${kind}`, {retainedWhileChecking: true, clearedOnlyAfterAcceptance: true});
});

it('F2 superseded response cannot clear errors before the accepted dirty follow-up', async () => {
  const h = await setup(fixture(auth('connected', 3)), false); h.status.mockRejectedValueOnce(new Error('Keep until acceptance'));
  await h.app.refreshGitHubStatus(); await h.flush(); const first = deferred<GitHubConnectionStatus>(), second = deferred<GitHubConnectionStatus>();
  h.status.mockClear(); h.status.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
  const read = h.app.refreshGitHubStatus(); for (let i = 0; i < 8; i++) void h.app.refreshGitHubStatus();
  first.resolve(auth('connecting', 3)); await h.flush(); expect(h.status).toHaveBeenCalledTimes(2); expect(h.app.githubActivity.message).toBe('Keep until acceptance');
  second.resolve(auth('reconnect', 3, 'Final native reason')); await read; await h.flush(); expect(h.app.githubActivity.message).toBe(''); expect(h.settings()).toContain('Final native reason');
  evidence('shared-flight', {statusReads: 2, firstResponseDoesNotClearError: true});
});

it('F2 a hint ahead of an accepted status stays unresolved and public data remains linked', async () => {
  const h = await setup(fixture(auth('connected', 2)), false); h.payload = {...h.payload, github_connection: auth('reconnect', 3)};
  await h.app.refreshFromBackend(); await h.flush(); expect(h.app.getRawState().githubConnection?.generation).toBe(2);
  expect(h.app.githubActivity.message).toContain('Chưa xác nhận'); expect(h.app.getRawState().items[0].uuid).toBe('skill-qa'); expect(h.network).not.toHaveBeenCalled();
});

it('F2 quota-only data does not read status and same-generation subject hints use the accepted native identity', async () => {
  const h = await setup(undefined, false); h.status.mockClear();
  h.payload = {...h.payload, github_connection: {...h.native, quotas: [{resource: 'core', remaining: 50, limit: 60, reset_at: 1}]}};
  await h.app.refreshFromBackend(); await h.flush(); expect(h.status).not.toHaveBeenCalled();
  h.payload = {...h.payload, github_connection: {...h.native, subject: 99}};
  await h.app.refreshFromBackend(); await h.flush(); expect(h.status).toHaveBeenCalledTimes(1); expect(h.app.getRawState().githubConnection?.subject).toBe(42); expect(h.app.githubActivity.message).toBe('');
});

it('F2 an old provider cannot apply a pending readback or clear errors after unmount', async () => {
  const h = await setup(undefined, false), pending = deferred<GitHubConnectionStatus>();
  h.status.mockReturnValueOnce(pending.promise); h.payload = {...h.payload, github_connection: auth('reconnect', 2)};
  const read = h.app.refreshFromBackend(); await h.flush(); const saved = h.app.getRawState(); h.stop();
  pending.resolve(auth('reconnect', 2)); await read; await h.flush(); expect(h.app.getRawState()).toBe(saved); expect(saved.githubConnection?.generation).toBe(1); expect(h.network).not.toHaveBeenCalled();
});

it.each(['resolve', 'reject'] as const)('F01 ignores a detail %s after provider cleanup', async outcome => {
  const h = await setup(undefined, false);
  const state = h.app.getRawState();
  const p = { ...createDetailFixture(), contentLoaded: false };
  state.mp.catalog = [p];
  const pending = deferred<import('../src/services/tauri/tauriBackend').CatalogEntryDto>();
  vi.spyOn(tauriBackend, 'marketplaceEntryDetail').mockReturnValue(pending.promise);
  h.app.mpOpen(p); const saving = h.app.mpDownload(p); h.stop(); const before = JSON.stringify(state);
  if (outcome === 'reject') pending.reject({ code: 'GITHUB_OFFLINE', message: 'Late detail' });
  else pending.resolve({ entry_id: p.entryId!, key: p.key, name: p.n, description: p.d,
    repo: p.repo, category: p.g, path: p.path, commit_sha: p.commitSha!, rev: p.rev, date: p.date,
    license: p.license, requirements: p.req, risk: 'none', files: ['SKILL.md'], skill_md: 'Late body', status: 'Chưa tải' });
  await saving; for (let i = 0; i < 20; i++) await Promise.resolve();
  expect(JSON.stringify(state)).toBe(before); expect(p.contentLoaded).toBe(false);
});

function createDetailFixture() {
  return { key: 'qa/catalog:skills/a', entryId: 'saved-a', repo: 'qa/catalog', path: 'skills/a',
    commitSha: 'a'.repeat(40), n: 'QA detail', d: 'QA', g: 'Coding', date: '', license: 'MIT',
    req: '', rev: 'aaaaaaa', md: '', files: [] as string[], risk: 'none' as const };
}

it('F2 a successful status read preserves a real action error', async () => {
  const h = await setup(undefined, false); vi.spyOn(tauriBackend, 'githubDisconnect').mockRejectedValue(new Error('Cannot delete QA credential'));
  await h.app.runGitHubAction('disconnect'); await h.flush(); expect(h.app.githubActivity.message).toBe('Cannot delete QA credential');
  await h.app.refreshGitHubStatus(); await h.flush(); expect(h.settings()).toContain('Cannot delete QA credential');
});

function linked(app: AppActions) {
  const s = app.getRawState(), item = s.items[0], installation = s.inst[0], agent = s.agents[0];
  expect(s.items.length).toBeGreaterThan(0); expect(s.agents.length).toBeGreaterThan(0); expect(s.inst.length).toBeGreaterThan(0);
  expect(item.groupUuid).toBe('group-qa'); expect(s.backendMeta?.groupsByUuid['group-qa'].revision).toBe(7);
  expect(item.packageHash).toBe('a'.repeat(64)); expect(installation.ownerSkillUuid).toBe(item.uuid); expect(installation.agentUuid).toBe(agent.uuid);
  const pkg = packages.get(item.packageHash!); expect(pkg).toBeDefined(); expect(item.md).toBe(pkg!.skillMd); expect(item.files).toEqual(pkg!.files);
  expect(installation.id).toBe(item.id); expect(s.editor?.skillUuid).toBe(item.uuid);
  return JSON.parse(JSON.stringify({items: s.items, agents: s.agents, installations: s.inst, editor: s.editor, groups: s.groups, ids: s.backendMeta?.idBySkillUuid, groupLinks: s.backendMeta?.groupsByUuid, root: s.library, workspace: s.backendMeta?.workspaceUuid, sync: s.cloud}));
}
it('linked Skill/group/package/Agent/consumer/draft data survives all F1/F2 readback outcomes', async () => {
  const h = await setup(undefined, false), before = linked(h.app); const stages: string[] = [];
  linkedSnapshots.push({stage: 'before', data: before});
  const check = (stage: string) => {const data = linked(h.app); expect(data).toEqual(before); stages.push(stage); linkedSnapshots.push({stage, data});};
  h.native = auth('reconnect', 2); h.payload = {...h.payload, github_connection: h.native}; await h.app.refreshFromBackend(); await h.flush(); check('auth-only');
  h.payload = {...h.payload, catalog_repos: [{...h.payload.catalog_repos[0], next_refresh_at: undefined}]}; await h.app.refreshFromBackend(); await h.flush(); check('independent');
  h.payload = {...h.payload, github_connection: auth('connected', 3)}; h.status.mockRejectedValueOnce(new Error('QA IPC failure')); await h.app.refreshFromBackend(); await h.flush(); check('ipc-failure');
  h.status.mockResolvedValueOnce(auth('connected', 1)); await h.app.refreshGitHubStatus(); await h.flush(); check('lower-generation');
  h.status.mockResolvedValue(h.native); h.handlers.onLibraryChanged?.(); await h.flush(); check('independent-event');
  const pending = deferred<GitHubConnectionStatus>(); h.status.mockReturnValueOnce(pending.promise);
  h.native = auth('reconnect', 4); h.payload = {...h.payload, github_connection: h.native};
  const mixed = h.app.refreshFromBackend(); await h.flush(); h.handlers.onLibraryChanged?.(); pending.resolve(h.native); await mixed; await h.flush(); check('mixed-queue');
  h.stop(); check('unmount'); evidence('linked-data', {checkpoints: stages, skills: 1, customGroups: 1, packagesReferenced: 1, agents: 1, physicalInstallations: 1, consumerLinks: 1, drafts: 1, unchanged: true, realNativeData: false});
});

// R1: unknown and anonymous/0 share the existing public catalog timer identity.
const zero = (): GitHubConnectionStatus => ({configured: true, state: 'anonymous', generation: 0});
function futureFixture(deadline = 10_000, status = zero()) {
  const data = fixture(status);
  data.catalog_repos[0].next_refresh_at = new Date(Date.now() + deadline).toISOString();
  return data;
}
function counts(h: Awaited<ReturnType<typeof setup>>) {
  return {N: h.network.mock.calls.length, S: h.status.mock.calls.length, R: h.reads.mock.calls.length};
}
function delta(h: Awaited<ReturnType<typeof setup>>, before: ReturnType<typeof counts>) {
  const now = counts(h); return {N: now.N - before.N, S: now.S - before.S, R: now.R - before.R};
}
function stopped(h: Awaited<ReturnType<typeof setup>>) {
  h.stop(); expect(h.timers.size).toBe(0); expect(h.listeners.get('online')?.size).toBe(0);
  return {timers: h.timers.size, onlineListeners: h.listeners.get('online')?.size};
}

it('R1 probe Page: the original timer survives unknown to anonymous/0', async () => {
  const h = await setup(futureFixture(), false);
  h.app.getRawState().githubConnection = undefined; await h.mount();
  const timer = [...h.timers.keys()]; expect(timer).toHaveLength(1);
  h.app.getRawState().githubConnection = zero(); await h.renderPage();
  expect([...h.timers.keys()]).toEqual(timer); expect(h.network).not.toHaveBeenCalled();
  const before = counts(h); await vi.advanceTimersByTimeAsync(10_050); await h.flush();
  expect(delta(h, before)).toEqual({N: 1, S: 0, R: 1});
  evidence('R1-probe-page', {before: 'unknown', after: 'anonymous/0', timerRetained: true, callback: delta(h, before), cleanup: stopped(h)});
});

it('R1 probe Provider: bootstrap IPC failure then background anonymous/0 preserves the deadline', async () => {
  const h = await setup(futureFixture(), true, true);
  expect(h.app.getRawState().githubConnection).toBeUndefined(); expect(h.status).toHaveBeenCalledTimes(1);
  expect(h.app.githubActivity.message).toContain('Temporary status IPC failure');
  const timer = [...h.timers.keys()]; expect(timer).toHaveLength(1);
  h.handlers.onGitHubChanged?.(zero()); await h.flush();
  expect(h.app.getRawState().githubConnection).toEqual(zero()); expect(h.status).toHaveBeenCalledTimes(2);
  expect([...h.timers.keys()]).toEqual(timer); expect(h.network).not.toHaveBeenCalled();
  const recovery = counts(h); await vi.advanceTimersByTimeAsync(10_050); await h.flush();
  expect(delta(h, recovery)).toEqual({N: 1, S: 0, R: 1});
  evidence('R1-probe-provider', {recovery, callback: delta(h, recovery), timerRetained: true, cleanup: stopped(h)});
});

it.each([
  ['R1-T1', 10_000, 5_000, 10_050],
  ['R1-T2', 10_000, 10_025, 10_050],
  ['R1-T3', 10_000, 10_049, 10_050],
  ['R1-T4', 10_000, 10_200, 10_200],
  ['R1-T6', 100, 150, 250],
] as const)('%s keeps the original unknown/0 timer through recovery at %i/%i/%i ms', async (id, T, acceptedAt, dispatchedAt) => {
  const t0 = Date.now(), D = Math.max(250, T + 50), h = await setup(futureFixture(T), true, true);
  const original = [...h.timers.keys()]; expect(original).toHaveLength(1);
  expect(h.timerEvents[0].delay).toBe(D); expect(h.app.getRawState().githubConnection).toBeUndefined();
  const before = linked(h.app); linkedSnapshots.push({stage: `${id}-unknown`, data: before});
  const check = (stage: string) => {const data = linked(h.app); expect(data).toEqual(before); linkedSnapshots.push({stage: `${id}-${stage}`, data});};
  if (id === 'R1-T4') vi.setSystemTime(t0 + acceptedAt);
  else await vi.advanceTimersByTimeAsync(acceptedAt);
  h.handlers.onGitHubChanged?.(zero()); await h.flush();
  expect(Date.now() - t0).toBe(acceptedAt); expect(h.app.getRawState().githubConnection).toEqual(zero());
  expect(h.app.githubActivity.message).toBe(''); expect(h.network).not.toHaveBeenCalled(); check('accepted');
  expect([...h.timers.keys()]).toEqual(original); expect(h.timerEvents).toHaveLength(1);
  const recovery = counts(h); expect(recovery.S).toBe(2);
  if (id === 'R1-T4') await h.dispatchTimer(original[0]);
  else {
    await vi.advanceTimersByTimeAsync(D - acceptedAt - 1); await h.flush(); expect(h.network).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1); await h.flush();
  }
  expect(h.timerEvents[0].firedAt! - t0).toBe(dispatchedAt);
  expect(delta(h, recovery)).toEqual({N: 1, S: 0, R: 1}); expect(h.network.mock.calls[0][1]).toBe('auto'); check('callback');
  await vi.advanceTimersByTimeAsync(500); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1);
  const cleanup = stopped(h); check('cleanup');
  evidence(id, {t0: 0, T, D, acceptedAt, callbackAt: h.timerEvents[0].firedAt! - t0, generationBefore: 'unknown', generationAfter: 0, workspace: h.app.getRawState().backendMeta?.workspaceUuid, root: h.app.getRawState().library, recovery, callback: delta(h, recovery), timerRetained: true, linkedUnchanged: true, cleanup});
});

it('R1-T5 recovery after the settled deadline job does not run a catch-up refresh', async () => {
  const t0 = Date.now(), h = await setup(futureFixture(), true, true);
  // The catalog readback must not itself accept the recovery before this case's D+1 event.
  h.status.mockRejectedValueOnce(new Error('Still unavailable at deadline'));
  await vi.advanceTimersByTimeAsync(10_050); await h.flush();
  expect(h.network).toHaveBeenCalledTimes(1); expect(h.app.getRawState().mp.refreshing).toBe(false);
  expect(h.app.getRawState().githubConnection).toBeUndefined(); expect(h.app.githubActivity.message).toContain('Still unavailable at deadline');
  const before = counts(h); await vi.advanceTimersByTimeAsync(1); h.handlers.onGitHubChanged?.(zero()); await h.flush();
  expect(h.app.getRawState().githubConnection).toEqual(zero()); expect(h.network).toHaveBeenCalledTimes(1);
  expect(delta(h, before)).toEqual({N: 0, S: 1, R: 1});
  evidence('R1-T5', {t0: 0, T: 10_000, D: 10_050, acceptedAt: Date.now() - t0, callbackAt: h.timerEvents[0].firedAt! - t0, afterRecovery: delta(h, before), totalN: 1, cleanup: stopped(h)});
});

it.each([
  ['unknown-to-1', undefined, 1], ['0-to-1', 0, 1], ['1-to-2', 1, 2],
] as const)('R1 generation fence %s cancels old callbacks and keeps the new owner usable', async (id, previous, next) => {
  const h = await setup(futureFixture(10_000, auth('anonymous', previous ?? 0)), true, previous === undefined);
  expect(h.app.getRawState().githubConnection?.generation).toBe(previous);
  const oldTimer = [...h.timers.keys()][0], stale = h.callbacks.at(-1)!, oldOnline = [...h.listeners.get('online')!][0];
  await vi.advanceTimersByTimeAsync(5_000);
  h.native = auth('connected', next); h.payload = {...h.payload, github_connection: h.native};
  h.handlers.onGitHubChanged?.(h.native); await h.flush();
  expect(h.timers.has(oldTimer)).toBe(false); expect(h.timerEvents[0].cancelledAt).toBeDefined();
  const before = counts(h); stale(); await h.flush(); expect(delta(h, before)).toEqual({N: 0, S: 0, R: 0});
  expect(h.listeners.get('online')?.has(oldOnline)).toBe(true); // Online is not an auth trigger.
  await vi.advanceTimersByTimeAsync(5_050); await h.flush(); expect(delta(h, before)).toEqual({N: 1, S: 0, R: 1});
  evidence(`R1-${id}`, {oldGeneration: previous ?? 'unknown', newGeneration: next, oldCallback: {N: 0, S: 0, R: 0}, newCallback: delta(h, before), cleanup: stopped(h)});
});

it.each(['root', 'workspace', 'remount'] as const)('R1 %s cleanup fences the old owner while the current timer works', async change => {
  const h = await setup(futureFixture()), oldTimer = [...h.timers.keys()][0], stale = h.callbacks.at(-1)!, online = [...h.listeners.get('online')!][0];
  await vi.advanceTimersByTimeAsync(5_000);
  if (change === 'remount') {
    h.stopPage(); expect(h.timers.size).toBe(0); expect(h.listeners.get('online')?.size).toBe(0);
    await h.mount();
  } else {
    const state = h.app.getRawState();
    if (change === 'root') state.library = '/qa/r1-other-root';
    else state.backendMeta = {...state.backendMeta!, workspaceUuid: 'r1-other-workspace'};
    await h.renderPage();
  }
  expect(h.timers.has(oldTimer)).toBe(false); expect(h.listeners.get('online')?.has(online)).toBe(false);
  // Accept the new owner's full snapshot before measuring its timer's readback.
  const state = h.app.getRawState(); h.payload = {...h.payload, storage_root: state.library, workspace_uuid: state.backendMeta!.workspaceUuid};
  if (change !== 'remount') {await h.app.refreshFromBackend(); await h.flush();}
  const before = counts(h); stale(); online(); await h.flush(); expect(delta(h, before)).toEqual({N: 0, S: 0, R: 0});
  await vi.advanceTimersByTimeAsync(5_050); await h.flush(); expect(delta(h, before)).toEqual({N: 1, S: 0, R: 1});
  evidence(`R1-owner-${change}`, {oldTimerActive: false, oldListenerActive: false, oldCallbacks: {N: 0, S: 0, R: 0}, currentCallback: delta(h, before), cleanup: stopped(h)});
});

it.each(['disabled', 'future', 'quota', 'throttle'] as const)('R1 preserved callback respects the current %s frontend gate', async gate => {
  const h = await setup(futureFixture(), true, true);
  h.handlers.onGitHubChanged?.(zero()); await h.flush();
  if (gate === 'throttle') {
    // Seed the same owner's attempt within five minutes, without the rateExpired exception.
    h.app.mpRefresh(); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1);
  }
  // Manual refresh also owns a toast timer; dispatch the catalog deadline specifically.
  const timer = [...h.timerEvents].reverse().find(event => event.delay === 10_050 && h.timers.has(event.id))!.id;
  const state = h.app.getRawState();
  if (gate === 'disabled') state.mp.repos[0].enabled = false;
  if (gate === 'future' || gate === 'quota') state.mp.repos[0].nextRefreshAt = new Date(Date.now() + 60_000).toISOString();
  if (gate === 'quota') state.mp.repos[0].lastErrorCode = 'RATE_LIMITED';
  vi.setSystemTime(Date.now() + 10_050);
  const before = counts(h); await h.dispatchTimer(timer); expect(delta(h, before)).toEqual({N: 0, S: 0, R: 0});
  evidence(`R1-gate-${gate}`, {gate, needsLiveIndex: state.mp.repos[0].needsLiveIndex, enabled: state.mp.repos[0].enabled, nextRefreshAt: state.mp.repos[0].nextRefreshAt, lastErrorCode: state.mp.repos[0].lastErrorCode, now: Date.now(), seededAttempt: gate === 'throttle', callback: delta(h, before), cleanup: stopped(h)});
});

it('R1 timer, online and auto triggers share one pending job after anonymous/0 recovery', async () => {
  const h = await setup(futureFixture(), true, true); h.handlers.onGitHubChanged?.(zero()); await h.flush();
  const pending = deferred<any>(); h.network.mockReturnValueOnce(pending.promise);
  await vi.advanceTimersByTimeAsync(10_050); await h.flush(); expect(h.network).toHaveBeenCalledTimes(1);
  const before = counts(h); await h.online(); h.app.mpEnsureCatalog(); await h.flush();
  expect(delta(h, before)).toEqual({N: 0, S: 0, R: 0});
  pending.resolve([]); await h.flush(); expect(delta(h, before)).toEqual({N: 0, S: 0, R: 1});
  evidence('R1-single-flight', {totalN: 1, extraTriggerN: 0, completion: delta(h, before), cleanup: stopped(h)});
});
