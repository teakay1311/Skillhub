import type { AppState } from '../../types/models';
import { tauriBackend, extractErrorMessage } from './tauriBackend';

type StateRef = { current: AppState };
type RefreshResult = 'updated' | 'failed' | 'skipped';
const active = new WeakMap<StateRef, { workspace: string; promise: Promise<RefreshResult> }>();
const attempts = new WeakMap<StateRef, { signature: string; at: number }>();

function workspace(ref: StateRef): string {
  return `${ref.current.backendMeta?.workspaceUuid ?? ''}:${ref.current.library}`;
}

/** One native catalog request shared by automatic, retry and manual refresh. */
export function refreshMarketplaceCatalog(
  ref: StateRef,
  readback: () => Promise<void>,
  invalidate: () => void,
  render: () => void,
  manual = false,
): Promise<RefreshResult> {
  const state = ref.current;
  if (!state.productionMode || !state.backendMeta?.workspaceUuid) return Promise.resolve('skipped');
  const origin = workspace(ref);
  const running = active.get(ref);
  if (running?.workspace === origin) return running.promise;
  const enabled = state.mp.repos.filter(repo => repo.enabled);
  if (!enabled.length) return Promise.resolve('skipped');
  const now = Date.now();
  const signature = `${origin}:${enabled.map(r => r.repoId || r.repo).sort().join('|')}`;
  if (!manual) {
    if (!enabled.some(repo => (repo.needsLiveIndex && repo.lastErrorCode!=='RATE_LIMITED') || !repo.nextRefreshAt || !Number.isFinite(Date.parse(repo.nextRefreshAt)) || Date.parse(repo.nextRefreshAt) <= now)) return Promise.resolve('skipped');
    const last = attempts.get(ref);
    const rateExpired=enabled.some(r=>r.lastErrorCode==='RATE_LIMITED'&&r.nextRefreshAt&&Date.parse(r.nextRefreshAt)<=now);
    if (!rateExpired && last?.signature === signature && now - last.at < 5 * 60_000) return Promise.resolve('skipped');
  }
  attempts.set(ref, { signature, at: now });
  state.mp.refreshing = true;
  const job = { workspace: origin, promise: Promise.resolve<RefreshResult>('skipped') };
  const current = () => active.get(ref) === job && workspace(ref) === origin;
  active.set(ref, job);
  job.promise = (async (): Promise<RefreshResult> => {
    try {
      await tauriBackend.marketplaceRefreshIndex();
      if (!current()) return 'skipped';
      invalidate();
      await readback();
      return current() ? 'updated' : 'skipped';
    } catch (error) {
      if (!current()) return 'skipped';
      const info = extractErrorMessage(error);
      if (info.code === 'CANCELLED' || info.code === 'CATALOG_REFRESH_IN_PROGRESS') return 'skipped';
      // Other sources may already have committed. Read them back without touching the modal.
      invalidate();
      try { await readback(); } catch { /* Preserve the visible catalog if readback also fails. */ }
      if (current()) {
        ref.current.mp.connection = info.code === 'RATE_LIMITED' ? 'rate'
          : info.code === 'GITHUB_OFFLINE' ? 'offline' : 'error';
      }
      return 'failed';
    } finally {
      if (current()) {
        active.delete(ref);
        ref.current.mp.refreshing = false;
        render();
      }
    }
  })();
  render();
  return job.promise;
}

/** Detach UI ownership on unmount; native generation cancellation protects the store. */
export function detachCatalogRefresh(ref: StateRef): void {
  active.delete(ref);
  attempts.delete(ref);
  ref.current.mp.refreshing = false;
}
