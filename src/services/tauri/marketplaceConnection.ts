import type { MarketplaceRepo, MarketplaceConnection } from '../../types/models';

export function marketplaceConnection(repos: MarketplaceRepo[], now = Date.now()): MarketplaceConnection {
  const errors = repos.filter(r => r.enabled && r.lastErrorCode);
  if (errors.some(r => r.lastErrorCode === 'RATE_LIMITED' && Date.parse(r.nextRefreshAt || '') > now)) return 'rate';
  if (errors.some(r => r.lastErrorCode === 'GITHUB_OFFLINE')) return 'offline';
  return errors.length ? 'error' : 'ready';
}

export function marketplaceRetryAt(repos: MarketplaceRepo[], now = Date.now()): number | undefined {
  const deadlines = repos.filter(r => r.enabled && r.lastErrorCode === 'RATE_LIMITED')
    .map(r => Date.parse(r.nextRefreshAt || '')).filter(t => t > now);
  return deadlines.length ? Math.min(...deadlines) : undefined;
}
