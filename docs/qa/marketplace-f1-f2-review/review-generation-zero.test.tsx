import React from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {afterEach, expect, it, vi} from 'vitest';
const effects = vi.hoisted(() => ({pending: [] as Array<{fn: () => void | (() => void); deps?: unknown[]}>, installed: [] as Array<{deps?: unknown[]; cleanup?: void | (() => void)}> }));
vi.mock('react', async original => {
  const actual = await original<typeof import('react')>();
  return {...actual, useEffect: (fn: () => void | (() => void), deps?: unknown[]) => effects.pending.push({fn, deps})};
});
vi.mock('@tauri-apps/api/webview', () => ({getCurrentWebview: () => ({onDragDropEvent: async () => () => {}})}));
import * as Context from '../src/state/AppContext';
import {MarketplacePage} from '../src/components/pages/MarketplacePage';
import {createInitialAppState} from '../src/data/fixtures';
import {refreshMarketplaceCatalog} from '../src/services/tauri/catalogService';
import {tauriBackend} from '../src/services/tauri/tauriBackend';
const providerStops: Array<() => void> = [];
afterEach(() => {for (const effect of effects.installed) effect.cleanup?.(); for (const stop of providerStops.splice(0)) stop(); effects.installed = []; effects.pending = []; vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers();});
it('a future deadline must still run after unknown auth recovers to anonymous generation zero', async () => {
  vi.useFakeTimers(); vi.setSystemTime(new Date('2026-12-21T00:00:00Z'));
  vi.stubGlobal('window', {setTimeout: (fn: () => void, ms: number) => setTimeout(fn, ms), clearTimeout: (id: ReturnType<typeof setTimeout>) => clearTimeout(id), addEventListener: () => {}, removeEventListener: () => {}});
  const state = createInitialAppState(); state.productionMode = true; state.library = '/qa/generation-zero'; state.backendMeta = {...state.backendMeta!, workspaceUuid: 'qa-zero'};
  state.githubConnection = undefined; state.mp.catalog = []; state.mp.refreshing = false;
  state.mp.repos = [{repo: 'qa/catalog', repoId: 'repo-zero', enabled: true, state: 'ready', count: 0, needsLiveIndex: false, nextRefreshAt: new Date(Date.now() + 10_000).toISOString()}];
  const ref = {current: state}; const network = vi.spyOn(tauriBackend, 'marketplaceRefreshIndex').mockResolvedValue([]);
  const app = {state, catalogScheduleRevision: 1, getRawState: () => state, update: (fn: (s: typeof state) => void) => fn(state), mpEnsureCatalog: () => {void refreshMarketplaceCatalog(ref, async () => {}, () => {}, () => {});}};
  vi.spyOn(Context, 'useApp').mockReturnValue(app as ReturnType<typeof Context.useApp>);
  const render = () => {
    effects.pending = []; renderToStaticMarkup(<MarketplacePage/>);
    effects.pending.forEach((next, i) => {const old = effects.installed[i]; if (old?.deps && next.deps && old.deps.length === next.deps.length && old.deps.every((v, j) => Object.is(v, next.deps![j]))) return; old?.cleanup?.(); effects.installed[i] = {deps: next.deps, cleanup: next.fn()};});
  };
  render(); expect(network).not.toHaveBeenCalled();
  state.githubConnection = {configured: true, state: 'anonymous', generation: 0}; render();
  await vi.advanceTimersByTimeAsync(10_100);
  console.log('REVIEW_GENERATION_ZERO', JSON.stringify({before: 'unknown', after: 'anonymous/0', unchangedDeadline: true, refreshCallsAtDeadline: network.mock.calls.length}));
  expect(network).toHaveBeenCalledTimes(1);
});

it('the real provider can reach unknown to anonymous/0 while the Marketplace timer is mounted', async () => {
  vi.useFakeTimers(); vi.setSystemTime(new Date('2026-12-21T00:00:00Z'));
  vi.stubGlobal('window', {__TAURI_INTERNALS__: {}, location: {search: ''}, setTimeout: (fn: () => void, ms: number) => setTimeout(fn, ms), clearTimeout: (id: ReturnType<typeof setTimeout>) => clearTimeout(id), addEventListener: () => {}, removeEventListener: () => {}});
  vi.stubGlobal('document', {getElementById: () => null, addEventListener: () => {}, removeEventListener: () => {}});
  const native = {configured: true, state: 'anonymous', generation: 0};
  const data = {workspace_uuid: 'qa-zero', storage_root: '/qa/generation-zero', lang: 'vi', watch_enabled: false, groups: [], skills: [], trash: [], agents: [], installations: [], scan_roots: [], catalog_entries: [], device_profiles: [], conflict_backups: [], logs: [], capabilities: {}, github_connection: native,
    catalog_repos: [{repo_id: 'repo-zero', repo: 'qa/catalog', enabled: true, state: 'ready', count: 0, needs_live_index: false, next_refresh_at: new Date(Date.now() + 10_000).toISOString()}],
    sync_connection: {connected: false, name: '', folder_path: '', state: 'disconnected', status: '', auto_sync: false, paused: false, device_uuid: 'qa', device_name: 'QA', dataset_epoch: 1, remote_skill_count: 0, conflict_backup_count: 0, needs_first_setup: false, workspace_switched_store: false}};
  vi.spyOn(tauriBackend, 'appReadState').mockImplementation(async (_sections, id) => ({request_id: id, workspace_uuid: data.workspace_uuid, storage_root: data.storage_root, dataset_generation: 1, data}));
  const status = vi.spyOn(tauriBackend, 'githubConnectionStatus').mockRejectedValueOnce(new Error('Temporary status IPC failure')).mockResolvedValue(native);
  const network = vi.spyOn(tauriBackend, 'marketplaceRefreshIndex').mockResolvedValue([]);
  let handlers!: Parameters<typeof tauriBackend.subscribeEvents>[0]; vi.spyOn(tauriBackend, 'subscribeEvents').mockImplementation(async value => {handlers = value; return [];});
  let app!: ReturnType<typeof Context.useApp>; function Capture() {app = React.useContext(Context.AppContext)!; return null;}
  effects.pending = []; renderToStaticMarkup(<Context.AppProvider><Capture/></Context.AppProvider>);
  for (const effect of effects.pending) {const stop = effect.fn(); if (stop) providerStops.push(stop);}
  for (let i = 0; i < 16; i++) await Promise.resolve(); await vi.dynamicImportSettled(); for (let i = 0; i < 16; i++) await Promise.resolve();
  expect(handlers).toBeDefined(); expect(app.getRawState().githubConnection).toBeUndefined();
  vi.spyOn(Context, 'useApp').mockImplementation(() => ({...app, state: app.getRawState()}));
  const renderPage = () => {effects.pending = []; renderToStaticMarkup(<MarketplacePage/>); effects.pending.forEach((next, i) => {const old = effects.installed[i]; if (old?.deps && next.deps && old.deps.length === next.deps.length && old.deps.every((v, j) => Object.is(v, next.deps![j]))) return; old?.cleanup?.(); effects.installed[i] = {deps: next.deps, cleanup: next.fn()};});};
  renderPage(); expect(network).not.toHaveBeenCalled(); handlers.onGitHubChanged?.(native);
  for (let i = 0; i < 40; i++) await Promise.resolve(); expect(app.getRawState().githubConnection).toEqual(native); renderPage();
  await vi.advanceTimersByTimeAsync(10_100);
  console.log('REVIEW_PROVIDER_ZERO', JSON.stringify({statusReads: status.mock.calls.length, canonical: app.getRawState().githubConnection, dataAvailable: app.getRawState().mp.repos.length, refreshCallsAtDeadline: network.mock.calls.length}));
  expect(network).toHaveBeenCalledTimes(1);
});
