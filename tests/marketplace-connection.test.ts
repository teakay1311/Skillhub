import { expect, it } from 'vitest';
import { marketplaceConnection, marketplaceRetryAt } from '../src/services/tauri/marketplaceConnection';
import { extractErrorMessage } from '../src/services/tauri/tauriBackend';
it('expires rate warnings without claiming a successful refresh and ignores disabled sources', () => {
  const now = Date.now();
  const repo = { repo: 'qa/skills', enabled: true, state: 'error', count: 1, lastErrorCode: 'RATE_LIMITED', nextRefreshAt: new Date(now + 1000).toISOString() };
  expect(marketplaceConnection([repo], now)).toBe('rate');
  expect(marketplaceRetryAt([repo], now)).toBe(now + 1000);
  expect(marketplaceConnection([repo], now + 1001)).toBe('error');
  expect(marketplaceRetryAt([repo], now + 1001)).toBeUndefined();
  expect(marketplaceConnection([{ ...repo, enabled: false }], now)).toBe('ready');
  expect(extractErrorMessage({ code: 'RATE_LIMITED', message: 'wait', retry_after_secs: 42 }).retryAfterSecs).toBe(42);
});
