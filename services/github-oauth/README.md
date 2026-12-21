# Skillhub GitHub OAuth exchange

Product-owned GitHub OAuth App; public repositories only. Desktop uses browser authorization with PKCE S256 and a one-use loopback callback. The Worker only exchanges authorization codes and refresh tokens. Repository API requests go directly from desktop to GitHub.

## Registration and secrets

1. Register a **new OAuth App** in the intended GitHub account. Name: `Skillhub Marketplace`. Homepage: `https://github.com/teakay1311/Skillhub`. Callback: `http://127.0.0.1/github/callback` (GitHub permits the ephemeral loopback port to vary). Do not request repository, email or organization scopes. Desktop requests only `offline_access` for token renewal. Do not enable Device Flow.
2. Put its public client ID in `src-tauri/resources/github-oauth.json` and in the Worker's `GITHUB_CLIENT_ID` variable. The desktop refuses a client ID mismatch. The exchange URL is public configuration; it is not a secret.
3. The account owner generates the client secret and enters it directly in the Cloudflare dashboard's encrypted **Secret** field named `GITHUB_CLIENT_SECRET`. Never paste a secret into chat, code, shell arguments, a `.env` file, or the desktop frontend. Do not share another application's OAuth credentials.
4. Deploy from the repository root: `npx wrangler deploy --config services/github-oauth/wrangler.jsonc`. The deployment must preserve the existing secret. Check `/health` for `configured:true`; this checks presence, not validity of the secret.
5. Build the native app with `npm run build` and the existing Tauri build command. One isolated app sign-in/relaunch/local disconnect must pass before claiming live authentication is complete.

Current service: `https://skillhub-github-oauth.teakay1311.workers.dev`. Durable Object migrations are specific to this new Worker; no existing app projects or Library data are changed.

## Data and lifecycle

- Secrets travel only in TLS POST bodies between desktop, this Worker, and the fixed GitHub token endpoint. No generic upstream URL or client ID is accepted from callers.
- Access/refresh tokens are not persisted by the Worker. Only random sign-in session metadata (state, challenge, exact callback, ten-minute expiry) and short-lived hashed IP rate counters persist in its Durable Object. Sessions are consumed transactionally before exchange, including when the upstream reply is lost. No automatic POST retry.
- Worker observability is disabled. Application responses use `no-store`; provider descriptions and bodies are not forwarded; only allowlisted error codes and fixed diagnostic categories are returned. Input is bounded to 8 KiB/5 seconds, token response to 16 KiB/15 seconds. Edge IP rate limit: 20 POSTs/minute; at most 1,000 pending sessions.
- Desktop tokens are one local, non-synchronizing Keychain item, namespaced by bundle identifier. Optional-connection preference and account/source cooldowns live in the app's local data directory, outside the selected Library and backups. Startup restore runs in the background and cannot open Keychain authentication UI.
- Rotation is single-flight. The old refresh token is not retried after an ambiguous result or failed save. Persistent auto-restore is disabled before refresh and enabled only after the new bundle is saved.
- Disconnect fences existing GitHub work, disables restore, then deletes the local Keychain item. A deletion failure stays visible and retryable. It does **not** revoke the app grant or disconnect other Macs. To revoke the grant on all devices, the user can use GitHub's own Authorized OAuth Apps settings.
- Keep primary cooldowns per numeric GitHub user ID and resource; retain anonymous and origin-wide secondary cooldowns. Changing tokens or signing out cannot clear an existing runtime bucket. Cache/Library Skill identity does not depend on the GitHub account.

Run service tests with `node --test services/github-oauth/worker.test.mjs`. They use fake secrets only. Never enable request/body logging in production. Removing or disabling this Worker must leave cached Marketplace and local Library functionality available.

## Cloudflare runtime compatibility

Keep `fetch_redirect_error` explicitly enabled with compatibility date `2026-12-18`. Cloudflare enables `redirect: "error"` by default only from `2026-12-22`; without the flag the token request is rejected before it reaches GitHub. Keep fail-closed redirect handling instead of following redirects with credentials. See [Cloudflare compatibility flags](https://developers.cloudflare.com/workers/configuration/compatibility-flags/#reject-redirects-in-fetch).
