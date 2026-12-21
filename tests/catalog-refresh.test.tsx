import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it, vi } from 'vitest';
import { createInitialAppState } from '../src/data/fixtures';
import { detachCatalogRefresh, refreshMarketplaceCatalog } from '../src/services/tauri/catalogService';
import { tauriBackend } from '../src/services/tauri/tauriBackend';
import type { AppState } from '../src/types/models';
import { AppContext, AppProvider, useApp, type AppActions } from '../src/state/AppContext';
import { MarketplacePage } from '../src/components/pages/MarketplacePage';

afterEach(() => vi.restoreAllMocks());

function fixture() {
  const state = createInitialAppState();
  state.productionMode = true;
  state.backendMeta = { workspaceUuid: 'catalog-qa' } as NonNullable<AppState['backendMeta']>;
  state.mp.repos = [{ repo: 'anthropics/skills', repoId: 'source-1', enabled: true, state: 'Bundled', count: 1, dataOrigin: 'bundled' }];
  state.modal = 'metadata'; state.draft = { name: 'Unsaved metadata' };
  return { current: state };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { resolve, promise };
}

it('shares auto/manual refresh and keeps the visible catalog, modal and draft', async () => {
  const ref = fixture();
  const catalog = ref.current.mp.catalog;
  const draft = ref.current.draft;
  const pending = deferred<[]>();
  const request = vi.spyOn(tauriBackend, 'marketplaceRefreshIndex').mockReturnValue(pending.promise);
  const readback = vi.fn(async () => { ref.current = { ...ref.current, mp: { ...ref.current.mp } }; });
  const invalidate = vi.fn(); const render = vi.fn();
  const first = refreshMarketplaceCatalog(ref, readback, invalidate, render);
  expect(ref.current.mp.refreshing).toBe(true);
  expect(refreshMarketplaceCatalog(ref, readback, invalidate, render, true)).toBe(first);
  expect(request).toHaveBeenCalledTimes(1);
  expect(request).toHaveBeenCalledWith(undefined, 'auto');
  expect(ref.current.mp.catalog).toBe(catalog);
  pending.resolve([]);
  expect(await first).toBe('updated');
  expect(readback).toHaveBeenCalledTimes(1);
  expect(invalidate).toHaveBeenCalledTimes(1);
  expect(ref.current.modal).toBe('metadata'); expect(ref.current.draft).toBe(draft);
  expect(ref.current.mp.refreshing).toBe(false);
  expect(await refreshMarketplaceCatalog(ref, readback, invalidate, render)).toBe('skipped');
});

it('reads partial success after a rate error and preserves data even if readback fails', async () => {
  const ref = fixture(); const catalog = ref.current.mp.catalog;
  vi.spyOn(tauriBackend, 'marketplaceRefreshIndex').mockRejectedValue({ code: 'RATE_LIMITED', title: 'Rate limit', message: 'Wait' });
  const readback = vi.fn().mockRejectedValue(new Error('Read unavailable'));
  expect(await refreshMarketplaceCatalog(ref, readback, vi.fn(), vi.fn())).toBe('failed');
  expect(readback).toHaveBeenCalledTimes(1);
  expect(ref.current.mp.connection).toBe('rate'); expect(ref.current.mp.catalog).toBe(catalog);
  expect(ref.current.modal).toBe('metadata'); expect(ref.current.draft.name).toBe('Unsaved metadata');
});

it('ignores late results after workspace or storage changes, and after unmount', async () => {
  for (const reason of ['workspace', 'storage', 'unmount']) {
    const ref = fixture(); const pending = deferred<[]>();
    vi.spyOn(tauriBackend, 'marketplaceRefreshIndex').mockReturnValue(pending.promise);
    const readback = vi.fn(async () => {}); const invalidate = vi.fn();
    const running = refreshMarketplaceCatalog(ref, readback, invalidate, vi.fn());
    if (reason === 'workspace') ref.current = { ...ref.current, backendMeta: { ...ref.current.backendMeta!, workspaceUuid: 'new-workspace' }, mp: { ...ref.current.mp, refreshing: false } };
    if (reason === 'storage') ref.current = { ...ref.current, library: '/qa/new-storage', mp: { ...ref.current.mp, refreshing: false } };
    if (reason === 'unmount') detachCatalogRefresh(ref);
    pending.resolve([]); expect(await running).toBe('skipped');
    expect(readback).not.toHaveBeenCalled(); expect(invalidate).not.toHaveBeenCalled();
    expect(ref.current.modal).toBe('metadata');
    vi.restoreAllMocks();
  }
});

it('respects backend freshness, rate cooldown and disabled sources', async () => {
  const ref = fixture(); const request = vi.spyOn(tauriBackend, 'marketplaceRefreshIndex').mockResolvedValue([]);
  const readback = vi.fn(async () => {});
  ref.current.mp.repos[0].nextRefreshAt = new Date(Date.now() + 86_400_000).toISOString();
  expect(await refreshMarketplaceCatalog(ref, readback, vi.fn(), vi.fn())).toBe('skipped');
  expect(request).not.toHaveBeenCalled();
  ref.current.mp.repos[0].enabled = false;
  expect(await refreshMarketplaceCatalog(ref, readback, vi.fn(), vi.fn(), true)).toBe('skipped');
  expect(request).not.toHaveBeenCalled();
});

it('renders the catalog while updating, without inserting a modal or blocking search', () => {
  const ref = fixture(); ref.current.modal = null; ref.current.mp.refreshing = true;
  ref.current.mp.repos = ref.current.mp.catalog.slice(0, 1).map(item => ({ repo: item.repo, count: 1, enabled: true, state: 'Bundled', dataOrigin: 'bundled' }));
  const actions = { state: ref.current, update: vi.fn(), openModal: vi.fn(), mpOpen: vi.fn(), mpAction: vi.fn(), mpRefresh: vi.fn(), mpFilter: vi.fn(), mpResetFilter: vi.fn() } as unknown as AppActions;
  const html = renderToStaticMarkup(<AppContext.Provider value={actions}><MarketplacePage /></AppContext.Provider>);
  expect(html).toContain('Bạn vẫn có thể duyệt danh mục');
  expect(html).toContain('field-mpsearch'); expect(html).toContain('mp-row');
  expect(html).not.toContain('role="dialog"');
});


it('a failed repository does not block reviewing an update from a healthy source', () => {
  let actions!: AppActions;
  const Capture = () => { actions = useApp(); return null; };
  renderToStaticMarkup(<AppProvider><Capture /></AppProvider>);
  const state = actions.getRawState(); state.productionMode = true; state.mp.connection = 'error';
  const item = { ...state.mp.catalog[0], risk: 'none' as const, license: 'MIT', backendStatus: 'Có cập nhật' };
  state.mp.catalog = [item];
  state.mp.repos = [{ repo: item.repo, enabled: true, state: 'Đã cập nhật', count: 1 },
    { repo: 'qa/failing', enabled: true, state: 'Lỗi', count: 0, lastErrorCode: 'NOT_FOUND' }];
  actions.mpAction(item);
  expect(state.modal).toBe('mpUpdate');
});


it('an evicted source is due immediately while an active rate deadline is retained', async () => {
  const ref = fixture(); const request = vi.spyOn(tauriBackend, 'marketplaceRefreshIndex').mockResolvedValue([]);
  ref.current.mp.repos[0] = { ...ref.current.mp.repos[0], count: 0, dataOrigin: 'pruned', nextRefreshAt: null, lastCheckedAt: null };
  expect(await refreshMarketplaceCatalog(ref, async () => {}, vi.fn(), vi.fn())).toBe('updated');
  expect(request).toHaveBeenCalledTimes(1);
  detachCatalogRefresh(ref);
  ref.current.mp.repos[0].nextRefreshAt = new Date(Date.now() + 60_000).toISOString();
  ref.current.mp.repos[0].lastErrorCode = 'RATE_LIMITED';
  expect(await refreshMarketplaceCatalog(ref, async () => {}, vi.fn(), vi.fn())).toBe('skipped');
  expect(request).toHaveBeenCalledTimes(1);
});

it('repeated cache replacement reads the winning cache and keeps the user draft', async () => {
  const ref = fixture(); const draft = ref.current.draft;
  vi.spyOn(tauriBackend, 'marketplaceRefreshIndex').mockRejectedValue({ code: 'CATALOG_CACHE_CHANGED', title: 'Cache changed', message: 'Retry' });
  const readback = vi.fn(async () => { ref.current.mp.catalog = []; });
  expect(await refreshMarketplaceCatalog(ref, readback, vi.fn(), vi.fn())).toBe('failed');
  expect(readback).toHaveBeenCalledTimes(1); expect(ref.current.mp.refreshing).toBe(false);
  expect(ref.current.modal).toBe('metadata'); expect(ref.current.draft).toBe(draft);
});

it('forces one live index for an incomplete snapshot while respecting active rate cooldown',async()=>{
  const ref=fixture();ref.current.mp.repos[0].nextRefreshAt=new Date(Date.now()+3600_000).toISOString();ref.current.mp.repos[0].needsLiveIndex=true;
  const request=vi.spyOn(tauriBackend,'marketplaceRefreshIndex').mockResolvedValue([]);
  expect(await refreshMarketplaceCatalog(ref,async()=>{},()=>{},()=>{})).toBe('updated');expect(request).toHaveBeenCalledTimes(1);
  const limited=fixture();Object.assign(limited.current.mp.repos[0],{needsLiveIndex:true,lastErrorCode:'RATE_LIMITED',nextRefreshAt:new Date(Date.now()+3600_000).toISOString()});
  expect(await refreshMarketplaceCatalog(limited,async()=>{},()=>{},()=>{})).toBe('skipped');expect(request).toHaveBeenCalledTimes(1);
});


it('forwards explicit manual mode and retains retry metadata', async () => {
  const ref = fixture();
  const request = vi.spyOn(tauriBackend, 'marketplaceRefreshIndex').mockResolvedValue([]);
  await refreshMarketplaceCatalog(ref, async () => {}, vi.fn(), vi.fn(), true);
  expect(request).toHaveBeenCalledWith(undefined, 'manual');
});


it('keeps a visible bounded retry notice if partial-success readback also fails', async () => {
  const ref=fixture();
  vi.spyOn(tauriBackend,'marketplaceRefreshIndex').mockRejectedValue({code:'RATE_LIMITED',message:'wait',retry_after_secs:60});
  await refreshMarketplaceCatalog(ref,async()=>{throw new Error('read failed');},vi.fn(),vi.fn());
  expect(ref.current.mp.networkError?.retryAt).toBeGreaterThan(Date.now());
  expect(ref.current.mp.networkError?.code).toBe('RATE_LIMITED');
});
