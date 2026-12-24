import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AppContext, type AppActions, type RunBackendOptions } from '../src/state/AppContext';
import { useScanModalContent } from '../src/components/modals/ScanModals';
import { useMarketplaceModalContent } from '../src/components/modals/MarketplaceModals';
import type { ModalContentResult } from '../src/components/modals/CoreModals';
import { buildScenarioState } from '../src/scenarios/scenarios';
import { tauriBackend } from '../src/services/tauri/tauriBackend';
import type { AppState, ModalType } from '../src/types/models';

function elements(node: React.ReactNode): React.ReactElement<Record<string, any>>[] {
  return React.Children.toArray(node).flatMap((child) => React.isValidElement<Record<string, any>>(child)
    ? [child, ...elements(child.props.children)] : []);
}
function harness(state: AppState) {
  const pending: Promise<unknown>[] = [];
  const notify = vi.fn();
  const actions = {
    state,
    getRawState: () => state,
    update: (fn: (s: AppState) => void) => fn(state),
    notify,
    openModal: (modal: ModalType, draft = {}) => { state.modal = modal; state.draft = draft; },
    closeModal: () => { state.modal = null; },
    runBackend: <T,>(task: () => Promise<T>, opts: RunBackendOptions<T> = {}) => {
      if(opts.progressTitle){state.modal='progress';state.draft={title:opts.progressTitle};}
      const promise = task().then((value) => { if (opts.toast) notify(opts.toast); opts.onSuccess?.(value); return value; })
        .catch((e) => { opts.onError?.({ title: 'Error', message: e.message }); return null; });
      pending.push(promise); return promise;
    },
  } as unknown as AppActions;
  function content(group: 'scan' | 'mp' = 'scan') {
    let captured: ModalContentResult | null = null;
    const Capture = () => {
      captured = group === 'scan' ? useScanModalContent(state.modal!) : useMarketplaceModalContent(state.modal!);
      return <>{captured?.body}{captured?.foot}</>;
    };
    const html = renderToStaticMarkup(<AppContext.Provider value={actions}><Capture /></AppContext.Provider>);
    const result = captured as ModalContentResult | null;
    if (!result) throw new Error('Expected modal');
    const all = [...elements(result.body), ...elements(result.foot)];
    return { html, find: (label: string) => {
      const found = all.find((e) => e.props.label === label);
      if (!found) throw new Error(`Missing ${label}`);
      return found.props;
    } };
  }
  return { content, notify, flush: () => Promise.all(pending) };
}
afterEach(() => vi.restoreAllMocks());

describe('Final review: scan forms, readonly preview and ad-hoc Marketplace', () => {
  it('U1: switches Global-only agents, retains draft on empty/error and toasts only a real addition', async () => {
    const state = buildScenarioState('scan-add-root');
    state.productionMode = true;
    state.agents = [
      { n: 'Project Agent', path: '/qa/one', found: true, uuid: 'one', supportsProject: true },
      { n: 'Custom', path: '/qa/two', found: true, uuid: 'two', isCustom: true, supportsProject: false },
    ];
    state.backendMeta = { ...state.backendMeta, agentUuidByName: { 'Project Agent': 'one', Custom: 'two' } } as NonNullable<AppState['backendMeta']>;
    state.draft = { path: '/qa/project', agent: 'Project Agent', scope: 'Project' };
    const h = harness(state);
    h.content().find('Agent').onChange('Custom');
    expect(state.draft.scope).toBe('Global');
    const view = h.content();
    expect(view.find('Phạm vi').options).toEqual(['Global']);
    const spy = vi.spyOn(tauriBackend, 'scanRootAdd').mockResolvedValueOnce([]).mockRejectedValueOnce(new Error('Permission denied'))
      .mockResolvedValueOnce([{ root_uuid: 'root', agent_uuid: 'two', agent_name: 'Custom', scope: 'Global', canonical_path: '/qa/project', enabled: true, permission_state: 'ok' }]);
    view.find('Thêm').onClick(); await h.flush();
    expect(spy).toHaveBeenLastCalledWith('/qa/project', 'Global', 'two');
    expect(state.modal).toBe('scanAddRoot'); expect(state.draft.path).toBe('/qa/project');
    expect(state.draft.err).toContain('Không có thư mục'); expect(h.notify).not.toHaveBeenCalled();
    h.content().find('Thêm').onClick(); await h.flush();
    expect(state.draft.err).toBe('Permission denied'); expect(state.draft.path).toBe('/qa/project');
    expect(h.notify).not.toHaveBeenCalled();
    h.content().find('Thêm').onClick(); await h.flush();
    expect(state.modal).toBe('scanRoots'); expect(h.notify).toHaveBeenCalledExactlyOnceWith('Đã thêm thư mục quét.');
  });

  it('U1 Mock: uses the same Global-only scope even with a stale Project draft', () => {
    const state = buildScenarioState('scan-add-root');
    state.agents = [{ n: 'Custom', path: '/qa/custom', found: true, isCustom: true, supportsProject: false }];
    state.draft = { path: '/qa/new', agent: 'Custom', scope: 'Project' };
    const h = harness(state); const view = h.content();
    expect(view.find('Phạm vi').value).toBe('Global');
    view.find('Thêm').onClick();
    expect(state.scan.roots.at(-1)?.scope).toBe('Global');
  });

  it('S3 UI: blocked content remains hidden even when the preview draft was open', () => {
    const state = buildScenarioState('scan-symlink'); state.productionMode = true;
    const observed = state.scan.observed.find((o) => o.key === state.draft.key)!;
    observed.contentReadable = false; observed.contentBlockReason = 'Đích chưa có nguồn đọc được cấp quyền.';
    observed.md = 'STALE_CONTENT_MUST_NOT_RENDER'; state.draft.preview = true;
    observed.locations[0].sourcePaths = ['/qa/agent/linked'];
    const view = harness(state).content();
    expect(view.find('Xem SKILL.md').disabled).toBe(true);
    expect(view.html).toContain('/qa/agent/linked'); expect(view.html).toContain('chưa có nguồn đọc');
    expect(view.html).not.toContain('STALE_CONTENT_MUST_NOT_RENDER');
    observed.sensitive = true;
    expect(harness(state).content().html).toContain('Hãy xử lý nguồn và quét lại.');
    observed.sensitive = false;
    observed.contentReadable = true; observed.contentBlockReason = null;
    expect(harness(state).content().find('Xem SKILL.md').disabled).toBe(false);
    state.modal = 'scanCompare'; observed.contentReadable = false;
    const compare = harness(state).content();
    expect(compare.html).not.toContain('STALE_CONTENT_MUST_NOT_RENDER');
    expect(compare.find('Thêm bản riêng').disabled).toBe(true);
  });

  it('R3 UI: a rescan warning does not disable a newly verified independent source', async () => {
    const state = buildScenarioState('scan-symlink'); state.productionMode = true;
    const observed = state.scan.observed.find((o) => o.key === state.draft.key)!;
    observed.backendStateCode = 'new'; observed.invalid = false; observed.sensitive = false;
    observed.hasWritable = true; observed.hasProtected = false; observed.contentReadable = true;
    state.backendMeta = { ...(state.backendMeta || {}), lastScanRunUuid: 'fresh-B', capabilities: { scan_cache_requires_rescan: true } } as AppState['backendMeta'];
    state.modal = 'scanResults'; const h = harness(state);
    expect(h.content().html).toContain('Các nguồn hợp lệ vẫn có thể sử dụng');
    state.modal = 'scanDetail';
    const spy = vi.spyOn(tauriBackend, 'scanAdopt').mockResolvedValue({ operation_id: 'qa', title: 'OK', message: 'OK',
      ok_count: 1, error_count: 0, skipped_count: 0, linked_count: 1, cancelled: false, rows: [], lines: [] });
    h.content().find('Thêm vào thư viện').onClick(); await h.flush();
    expect(spy).toHaveBeenCalledWith({ run_uuid: 'fresh-B', items: [{ candidate_id: observed.key, action: 'import' }] });
  });

  it('M1: maps package hash from inspected URLs into the same catalog model as bootstrap', async () => {
    const state = buildScenarioState('scan-add-root'); state.productionMode = true;
    state.modal = 'mpUrl'; state.draft = { url: 'https://github.com/org/repo/tree/main/demo' };
    const entry = { entry_id: 'adhoc', key: 'org/repo:demo', commit_sha: 'a'.repeat(40), package_hash: 'b'.repeat(64),
      name: 'demo', description: 'demo', repo: 'org/repo', category: 'Khác', path: 'demo', date: '', license: '', requirements: '', rev: '',
      skill_md: '---\nname: demo\ndescription: demo\n---\n', files: ['SKILL.md'], risk: 'none' as const, status: 'Chưa tải' };
    vi.spyOn(tauriBackend, 'marketplaceInspectUrl').mockResolvedValue(entry);
    const h = harness(state); h.content('mp').find('Xem trước').onClick(); await h.flush();
    expect(state.mp.catalog.find((item) => item.key === entry.key)?.packageHash).toBe(entry.package_hash);
    expect(state.modal).toBe('mpUrlPreview');
  });
});
