// OAuth exchange only. No repository proxy and no persisted access/refresh tokens.
const HEADERS = { 'content-type': 'application/json', 'cache-control': 'no-store', 'pragma': 'no-cache', 'x-content-type-options': 'nosniff' };
const reply = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: HEADERS });
const invalid = () => reply({ error: 'invalid_request' }, 400);
const base64url = bytes => btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
const safeString = (value, min = 1, max = 2048) => typeof value === 'string' && value.length >= min && value.length <= max && !/[\x00-\x20\x7f]/.test(value);
async function boundedText(message, limit, timeout = 5000) {
  const reader = message.body?.getReader();
  if (!reader) return '';
  let timer;
  try {
    return await Promise.race([
      (async () => {
        const chunks = []; let size = 0;
        for (;;) {
          const { done, value } = await reader.read();
          if (done) break;
          size += value.byteLength;
          if (size > limit) throw new Error('body_too_large');
          chunks.push(value);
        }
        const bytes = new Uint8Array(size); let offset = 0;
        for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.length; }
        return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
      })(),
      new Promise((_, reject) => { timer = setTimeout(() => reject(new Error('body_timeout')), timeout); }),
    ]);
  } finally { clearTimeout(timer); await reader.cancel().catch(() => {}); }
}
export function validCallback(value) {
  try {
    const u = new URL(value);
    return u.protocol === 'http:' && u.hostname === '127.0.0.1' && /^\d+$/.test(u.port) && Number(u.port) >= 1024 && u.pathname === '/github/callback' && !u.search && !u.hash && !u.username && !u.password;
  } catch { return false; }
}
export function validTokenResponse(data) {
  return safeString(data?.access_token) && data.token_type?.toLowerCase() === 'bearer'
    && typeof data.scope === 'string' && data.scope.split(/[ ,]+/).every(scope => !scope || scope === 'offline_access')
    && (!data.refresh_token || safeString(data.refresh_token))
    && (!data.expires_in || (Number.isSafeInteger(data.expires_in) && data.expires_in > 0))
    && (!data.refresh_token_expires_in || (Number.isSafeInteger(data.refresh_token_expires_in) && data.refresh_token_expires_in > 0));
}
class ExchangeError extends Error {
  constructor(code, phase) { super(code); this.code = code; this.phase = phase; }
}
const PROVIDER_ERRORS = new Set(['incorrect_client_credentials', 'redirect_uri_mismatch', 'bad_verification_code', 'invalid_grant', 'invalid_refresh_token', 'expired_token', 'access_denied']);
function tokenShape(data) {
  if (!safeString(data?.access_token)) return 'access_token';
  if (data.token_type?.toLowerCase() !== 'bearer') return 'token_type';
  if (typeof data.scope !== 'string') return 'scope_type';
  if (!data.scope.split(/[ ,]+/).every(s => !s || s === 'offline_access')) return 'scope_privileges';
  return 'expiry_or_refresh';
}
export async function tokenRequest(env, parameters, fetcher = fetch) {
  // No retry: an exchange/rotation may have succeeded even when the reply was lost.
  let response;
  try { response = await fetcher('https://github.com/login/oauth/access_token', {
    method: 'POST', redirect: 'error', signal: AbortSignal.timeout(15000),
    headers: { accept: 'application/json', 'content-type': 'application/json' },
    body: JSON.stringify({ client_id: env.GITHUB_CLIENT_ID, client_secret: env.GITHUB_CLIENT_SECRET, ...parameters }),
  }); } catch (error) {
    const message = String(error?.message || '');
    const phase = /redirect/i.test(message) ? 'redirect_mode'
      : /illegal invocation|incorrect.*this/i.test(message) ? 'fetch_binding'
      : /AbortSignal|timeout/i.test(message) ? 'timeout'
      : /circular|stringify/i.test(message) ? 'serialization'
      : /unsupported|not implemented/i.test(message) ? 'runtime_capability'
      : 'network';
    throw new ExchangeError('provider_unavailable', phase);
  }
  if (!response.ok) throw new ExchangeError('provider_http_error', String(response.status));
  let body;
  try { body = await boundedText(response, 16384, 15000); } catch { throw new ExchangeError('provider_response_read'); }
  let data;
  try { data = JSON.parse(body); } catch { throw new ExchangeError('provider_response_format'); }
  if (PROVIDER_ERRORS.has(data?.error)) throw new ExchangeError(data.error);
  if (!validTokenResponse(data)) throw new ExchangeError('invalid_token_response', tokenShape(data));
  // Allowlist returned fields. Provider diagnostics can contain secrets and are never forwarded.
  return reply(Object.fromEntries(['access_token', 'refresh_token', 'expires_in', 'refresh_token_expires_in', 'token_type', 'scope'].filter(k => data[k] !== undefined).map(k => [k, data[k]])));
}
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method === 'GET' && url.pathname === '/health') return reply({ service: 'skillhub-github-oauth', configured: Boolean(env.GITHUB_CLIENT_ID && env.GITHUB_CLIENT_SECRET) });
    if (request.method !== 'POST' || !['/session', '/exchange', '/refresh'].includes(url.pathname) || url.search || request.headers.has('origin') || request.headers.get('x-skillhub-client') !== 'desktop-v1' || request.headers.get('content-type')?.split(';')[0] !== 'application/json') return invalid();
    if (!env.GITHUB_CLIENT_ID || !env.GITHUB_CLIENT_SECRET) return reply({ error: 'not_configured' }, 503);
    if (Number(request.headers.get('content-length') || 0) > 8192) return invalid();
    // Hash the edge IP; neither address nor credentials are written to application logs.
    const ip = request.headers.get('cf-connecting-ip');
    if (!ip) return invalid();
    const fingerprint = base64url(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(ip)));
    const stub = env.AUTH_GATE.get(env.AUTH_GATE.idFromName('oauth-gate'));
    let text;
    try { text = await boundedText(request, 8192); } catch { return invalid(); }
    return stub.fetch(new Request(`https://gate${url.pathname}`, { method: 'POST', headers: { 'x-client-bucket': fingerprint }, body: text }));
  },
};
export class AuthGate {
  constructor(state, env) { this.state = state; this.env = env; }
  async fetch(request) {
    let phase = 'rate_limit';
    try {
      const now = Date.now();
      const bucket = `rate:${request.headers.get('x-client-bucket')}:${Math.floor(now / 60000)}`;
      const admitted = await this.state.storage.transaction(async store => {
        const count = (await store.get(bucket)) || 0;
        if (count >= 20) return false;
        await store.put(bucket, count + 1);
        return true;
      });
      if (!admitted) return reply({ error: 'slow_down' }, 429);
      if (!(await this.state.storage.getAlarm()) || await this.state.storage.getAlarm() > now + 60000) await this.state.storage.setAlarm(now + 60000);
      phase = 'request_body';
      const data = JSON.parse(await request.text());
      const path = new URL(request.url).pathname;
      if (path === '/session') {
        if (!/^[A-Za-z0-9_-]{43}$/.test(data.state) || !/^[A-Za-z0-9_-]{43}$/.test(data.challenge) || !validCallback(data.redirect_uri)) return invalid();
        if ((await this.state.storage.list({ prefix: 'session:', limit: 1000 })).size >= 1000) return reply({ error: 'busy' }, 429);
        const session_id = base64url(crypto.getRandomValues(new Uint8Array(32)));
        // Only challenge, state and callback metadata persist, for ten minutes maximum.
        await this.state.storage.put(`session:${session_id}`, { state: data.state, challenge: data.challenge, redirect_uri: data.redirect_uri, expires: now + 600000 });
        return reply({ session_id, client_id: this.env.GITHUB_CLIENT_ID });
      }
      if (path === '/exchange') {
        phase = 'pkce';
        if (!/^[A-Za-z0-9_-]{43}$/.test(data.session_id) || !/^[A-Za-z0-9._~-]{43,128}$/.test(data.verifier) || !safeString(data.code)) return invalid();
        const challenge = base64url(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(data.verifier)));
        phase = 'session_consume';
        const pending = await this.state.storage.transaction(async store => {
          const key = `session:${data.session_id}`;
          const value = await store.get(key);
          if (!value || value.expires <= now || value.challenge !== challenge || value.state !== data.state) return null;
          // Consume before the provider call; ambiguous errors require a fresh sign-in.
          await store.delete(key);
          return value;
        });
        if (!pending) return invalid();
        phase = 'provider_exchange';
        return await tokenRequest(this.env, { code: data.code, redirect_uri: pending.redirect_uri, code_verifier: data.verifier });
      }
      if (path === '/refresh' && safeString(data.refresh_token)) {
        return await tokenRequest(this.env, { grant_type: 'refresh_token', refresh_token: data.refresh_token });
      }
      return invalid();
    } catch (error) { return reply(error instanceof ExchangeError ? { error: error.code, ...(error.phase ? { phase: error.phase } : {}) } : { error: 'exchange_failed', phase }, 502); }
  }
  async alarm() {
    const now = Date.now();
    const entries = await this.state.storage.list();
    for (const [key, value] of entries) {
      if ((key.startsWith('session:') && value.expires <= now) || (key.startsWith('rate:') && Number(key.split(':').at(-1)) < Math.floor(now / 60000) - 1)) await this.state.storage.delete(key);
    }
    if ((await this.state.storage.list({ limit: 1 })).size) await this.state.storage.setAlarm(now + 60000);
  }
}
