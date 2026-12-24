import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it, vi } from 'vitest';
import * as App from '../src/state/AppContext';
import { createInitialAppState } from '../src/data/fixtures';
import { SettingsPage } from '../src/components/pages/SettingsPage';
import { useScanModalContent } from '../src/components/modals/ScanModals';
import { useCloudModalContent } from '../src/components/modals/CloudModals';
import { Button } from '../src/components/common/FormControls';
import { tauriBackend } from '../src/services/tauri/tauriBackend';

afterEach(() => vi.restoreAllMocks());

function context() {
  const state = createInitialAppState();
  state.productionMode = true;
  const ctx = {
    state,
    githubActivity: { operation: null, checking: false, message: '' },
    refreshGitHubStatus: vi.fn(async () => {}), runGitHubAction: vi.fn(async () => {}),
    update: (fn: (s: typeof state) => void) => fn(state),
    openModal: vi.fn(), closeModal: vi.fn(), notify: vi.fn(),
    nav: vi.fn(), openDetail: vi.fn(), showResult: vi.fn(), scanOpen: vi.fn(), scanStart: vi.fn(),
    cloudRun: vi.fn(), cloudConnect: vi.fn(), cloudDisconnect: vi.fn(),
    runBackend: vi.fn(async (task: () => Promise<unknown>, opts: any) => {
      const result = await task(); opts?.onSuccess?.(result); return result;
    }),
  };
  vi.spyOn(App, 'useApp').mockReturnValue(ctx as unknown as ReturnType<typeof App.useApp>);
  return ctx;
}

function findButton(node: React.ReactNode, label: string): React.ReactElement<any> | undefined {
  for (const child of React.Children.toArray(node)) {
    if (!React.isValidElement<{ label?: string; children?: React.ReactNode }>(child)) continue;
    if (child.type === Button && child.props.label === label) return child;
    const found = findButton(child.props.children, label); if (found) return found;
  }
}

it('IC6 exposes archived backups while disconnected and keeps restore availability', () => {
  const ctx = context(); ctx.state.cloud.connected = false;
  ctx.state.cloud.conflictBackups = [{ key: 'qa', local: null, remote: null, choice: 'remote', availableOffline: true }];
  expect(renderToStaticMarkup(<SettingsPage />)).toContain('Bản sao xung đột');
  let content: ReturnType<typeof useCloudModalContent>;
  const Shell = () => { content = useCloudModalContent('cloudBackups'); return <>{content?.body}</>; };
  expect(renderToStaticMarkup(<Shell />)).toContain('Khôi phục bản sao');
  expect(ctx.openModal).not.toHaveBeenCalledWith('cloudConnect');
  ctx.state.cloud.conflictBackups[0].availableOffline = false;
  const unavailable = renderToStaticMarkup(<Shell />);
  expect(unavailable).toContain('Chưa có dữ liệu trên máy'); expect(unavailable).toContain('disabled=""');
});

it('BUG59 global-only selection normalizes Project and never toasts success for no additions', async () => {
  const ctx = context(); const agent = ctx.state.agents[0]; agent.supportsProject = false;
  ctx.state.draft = { agent: agent.n, scope: 'Project', path: '/qa/extra' };
  ctx.state.backendMeta = { agentUuidByName: { [agent.n]: 'agent-qa' } } as NonNullable<typeof ctx.state.backendMeta>;
  agent.uuid = 'agent-qa';
  vi.spyOn(tauriBackend, 'scanRootAdd').mockResolvedValue([]);
  let content: ReturnType<typeof useScanModalContent>;
  const Shell = () => { content = useScanModalContent('scanAddRoot'); return <>{content?.body}</>; };
  const html = renderToStaticMarkup(<Shell />);
  const scope = html.match(/<select[^>]*data-field="scanscope"[^>]*>(.*?)<\/select>/)?.[1] || '';
  expect(scope).toContain('Global'); expect(scope).not.toContain('Project');
  findButton(content!.foot, 'Thêm')!.props.onClick();
  await vi.waitFor(() => expect(ctx.state.draft.err).toContain('Không có thư mục mới'));
  expect(tauriBackend.scanRootAdd).toHaveBeenCalledWith('/qa/extra', 'Global', expect.anything());
  expect(ctx.notify).not.toHaveBeenCalled(); expect(ctx.openModal).not.toHaveBeenCalled();
});
