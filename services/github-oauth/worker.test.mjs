import { test } from 'node:test';
import assert from 'node:assert/strict';
import { AuthGate, validCallback, validTokenResponse, tokenRequest } from './worker.mjs';
const env = { GITHUB_CLIENT_ID: 'public-client-id', GITHUB_CLIENT_SECRET: 'TEST-ONLY' };
function fixture() {
  const map = new Map();
  const store = { get: async k => map.get(k), put: async (k,v) => map.set(k,v), delete: async k => map.delete(k), setAlarm: async () => {}, getAlarm: async () => null, list: async () => map, transaction: async fn => fn(store) };
  const gate = new AuthGate({ storage: store }, env);
  return { gate, map, send: (path, data) => gate.fetch(new Request(`https://gate/${path}`, {method:'POST',headers:{'x-client-bucket':'test'},body:JSON.stringify(data)})) };
}
test('only exact loopback callbacks and public-only token scopes are accepted', () => {
  assert(validCallback('http://127.0.0.1:49152/github/callback'));
  for (const url of ['http://localhost:49152/github/callback','http://0.0.0.0:49152/github/callback','https://evil.example/github/callback','http://127.0.0.1:49152/github/callback?next=evil','http://127.0.0.1:80/github/callback']) assert(!validCallback(url));
  assert(validTokenResponse({access_token:'token',token_type:'bearer',scope:''}));
  assert(!validTokenResponse({access_token:'token',token_type:'bearer',scope:'repo'}));
});
test('a session binds PKCE, is consumed once, and errors never expose provider secrets', async () => {
  const f = fixture(); const verifier = 'a'.repeat(43);
  const challenge = Buffer.from(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(verifier))).toString('base64url');
  const start = await (await f.send('session',{state:'s'.repeat(43),challenge,redirect_uri:'http://127.0.0.1:49152/github/callback'})).json();
  assert(start.session_id);
  const oldFetch = globalThis.fetch; let calls = 0;
  globalThis.fetch = async () => { calls++; throw new Error('TEST-ONLY provider secret'); };
  try {
    assert.equal((await f.send('exchange',{session_id:start.session_id,state:'s'.repeat(43),code:'one-use-code',verifier:'b'.repeat(43)})).status,400);
    const result = await f.send('exchange',{session_id:start.session_id,state:'s'.repeat(43),code:'one-use-code',verifier});
    assert.equal(result.status,502); assert(!(await result.text()).includes('TEST-ONLY'));
    assert.equal((await f.send('exchange',{session_id:start.session_id,state:'s'.repeat(43),code:'one-use-code',verifier})).status,400);
    assert.equal(calls,1);
  } finally { globalThis.fetch=oldFetch; }
});
test('fixed exchange endpoint and allowlisted reply never forward secrets or extra privileges', async () => {
  let destination; let options;
  const response = await tokenRequest(env,{code:'one-use'},async (url,init) => {destination=url;options=init;return Response.json({access_token:'safe-token',token_type:'bearer',scope:'',client_secret:'TEST-ONLY'});});
  assert.equal(destination,'https://github.com/login/oauth/access_token'); assert.equal(options.redirect,'error');
  assert.equal(response.headers.get('cache-control'),'no-store'); assert(!(await response.text()).includes('TEST-ONLY'));
  await assert.rejects(tokenRequest(env,{},async()=>Response.json({access_token:'token',token_type:'bearer',scope:'repo'})));
});
test('only allowlisted provider error codes are disclosed, never descriptions or token data', async () => {
  await assert.rejects(tokenRequest(env,{},async()=>Response.json({error:'incorrect_client_credentials',error_description:'TEST-ONLY secret'})), e=>e.code==='incorrect_client_credentials' && !e.message.includes('TEST-ONLY'));
  await assert.rejects(tokenRequest(env,{},async()=>Response.json({access_token:'TEST-ONLY',token_type:'bearer'})), e=>e.code==='invalid_token_response' && e.phase==='scope_type' && !e.message.includes('TEST-ONLY'));
});
test('Worker deployment opts in to fail-closed redirect support for its compatibility date', async () => {
  const { readFile } = await import('node:fs/promises');
  const config=JSON.parse(await readFile(new URL('./wrangler.jsonc',import.meta.url),'utf8'));
  assert(config.compatibility_flags.includes('fetch_redirect_error'));
});
