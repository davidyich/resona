# Cloudflare sync for Resona

[Русский](README.ru.md)

This optional backend runs in your Cloudflare account. Resona can sync with either a private GitHub repository or this Worker. Each local library has one active sync connection; it does not mirror both services at once. Existing GitHub connections keep working without changes.

The Worker stores archive blobs in a private R2 bucket and the current archive revision in a SQLite-backed Durable Object for each library. It does not interpret recordings or hold the Resona encryption password. With encryption enabled, recordings, settings and audio are encrypted on the device before upload. Without encryption, anyone with access to the bucket can read them. The service can see library IDs, object sizes and access times in either mode.

## Deploy your server

You need Node.js 22.19 or newer, npm, and a Cloudflare account with Workers, R2 and SQLite Durable Objects available. Cloudflare usage and account limits apply; check [Workers limits](https://developers.cloudflare.com/workers/platform/limits/) and your account's pricing before deployment.

From a reviewed Resona source checkout:

```sh
cd sync/cloudflare-worker
npm ci
npx wrangler login
npx wrangler r2 bucket create resona-sync
```

If the bucket name is already in use, choose another name and update `r2_buckets[0].bucket_name` in `wrangler.jsonc`. You can also change the Worker `name`. Keep the R2 bucket private: do not enable public access or attach a public bucket domain. Do not configure lifecycle deletion of archive objects.

```sh
npm run check
npm run deploy
npx wrangler secret put LIBRARY_TOKENS
```

The last command prompts for the secret. Enter a JSON object mapping each library ID to its own random bearer token, for example `{"my-library":"<your-random-token>"}`. The placeholder is not a usable token. Generate at least 32 random bytes in your password manager and encode them as base64url. Store the token there for your devices. Library IDs use lowercase `a–z`, digits, `-` and `_`, start with a letter or digit, and contain at most 64 characters. Use different tokens for different libraries. No request is accepted until this secret is configured.

`LIBRARY_TOKENS` is a [Worker secret](https://developers.cloudflare.com/workers/configuration/secrets/), not a Cloudflare account API token. Never put it in `wrangler.jsonc`, source control or a public issue. The secret command replaces the whole JSON map: include all libraries that should remain accessible. To revoke access, remove that library's entry; to rotate its token, replace its value and update the token on each device. This does not erase the archive.

Save the HTTPS origin printed by Wrangler, such as `https://resona-sync.example.workers.dev`. A custom domain works too. Resona accepts only an HTTPS origin without a path, query, credentials or fragment, and refuses redirects. All devices should use the same origin. Keep the Worker namespace, Durable Object class and R2 binding stable during upgrades; redeploying this code with those bindings preserves storage. Renaming or deleting storage resources is not a migration procedure.

## Connect Resona

1. Open **Settings → Data → Sync** and choose **Cloudflare**.
2. Select **New archive** for a library ID that has no archive, or **Existing archive** to join one from another device.
3. Enter the **Worker endpoint**, **Library ID**, and that library's token.
4. Choose the same encryption setting on every device. For an existing encrypted archive, enter its Resona password. For a new archive, create or reuse the local library password as prompted. The bearer token and the encryption password serve different purposes.
5. Choose whether to include audio and enable automatic sync, then test the connection and create or connect the archive.

The connection check reads the archive and validates its password; it does not publish an archive. Connecting an existing archive merges it with local recordings. Concurrent edits keep conflict copies, and explicit deletions remain recorded. Settings sync uses the existing allowlist: tokens, passwords, server addresses and local permissions stay on the device. Resona saves connection credentials only after the initial sync succeeds, in the same local credential storage used by GitHub sync.

To change the endpoint, library ID or service, disconnect first. Local and remote recordings remain. Save the Resona password before disconnecting. Connecting to a new Cloudflare archive uploads the current local library; this does not migrate GitHub commit history or delete the GitHub archive. To retain audio when switching, download it into the local library first, then enable **Include audio** for the new archive. Disconnecting removes the active token from the device. Tokens are not shared between services. The offline `sync/read.mjs` reader supports GitHub archives only; local Resona CLI access still works.

## Protocol and limits

Requests use `Authorization: Bearer <library-token>` and never use cookies. There are no public listing or deletion endpoints. Responses are marked `Cache-Control: no-store`; do not add a caching proxy in front of this API.

| Request                                   | Behavior                                                                                                                     |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `GET /v1/libraries/{id}`                  | Returns protocol version 1, storage identity and the current head; `head: null` means no archive.                            |
| `PUT /v1/libraries/{id}/objects/{sha256}` | Stores bytes only if their SHA-256 Git blob hash matches the path.                                                           |
| `GET /v1/libraries/{id}/objects/{sha256}` | Reads a blob within that library. The client verifies its hash.                                                              |
| `PUT /v1/libraries/{id}/head`             | Takes `{expected, manifest, objects}`. `expected: "0"` creates the first head. Otherwise it must equal the current revision. |

Publication verifies that the manifest and newly uploaded objects exist, then compares and changes the head in a synchronous SQLite transaction. A stale writer receives HTTP 409. Resona reloads, merges and retries up to five times; it never forces a head update. The merge/encryption/archive format is shared with GitHub. Cloudflare sync baselines include the endpoint, library ID and server identity and cannot collide with GitHub baselines. This follows Cloudflare's [SQLite transaction API](https://developers.cloudflare.com/durable-objects/api/sqlite-storage-api/) and [R2 consistency model](https://developers.cloudflare.com/r2/reference/consistency/).

Each blob is limited to 16 MiB, including its encryption envelope. Audio still uses Resona's existing 6 MiB chunk limit. A publication request is limited to 1 MiB and 10,000 newly uploaded object references. Each reference requires an R2 existence check, so Cloudflare subrequest limits and Resona's 60-second request timeout may impose a lower practical batch size. Large audio uploads may require a higher Cloudflare limit or syncing without audio. Rejected publications leave the previous head intact; already uploaded blobs may remain unreferenced. If a response is lost after publication, retrying reads the current head before merging again.

This minimal server has no garbage collector, server-side history browser, automatic backups or account management UI. Deleted records remain tombstones in the archive; old and interrupted uploads stay in R2 and use storage. Back up the private bucket together with the library heads, and retain the encryption password separately. Never remove objects while devices are syncing. Production deployment, quotas, billing and backup/restore need to be verified in your own account.

## Local checks

```sh
npm ci
npm test
npm run check
```

Tests run the real Worker in local workerd via Miniflare with SQLite Durable Objects and R2 fixtures. They cover authentication, library isolation, first-writer races, stale CAS, missing objects, corruption, encrypted two-device convergence, conflicting audio, deletion conflicts, settings and edits during upload. `check` performs a Wrangler deployment dry run. Neither command deploys or needs production credentials.

For manual local HTTP testing, use `npm run dev` with a `.dev.vars` file containing a synthetic `LIBRARY_TOKENS` JSON string. Never use production tokens for fixtures. The desktop app intentionally requires HTTPS; automated tests route its HTTPS requests to the local runtime.

This implementation was written for Resona using official Cloudflare API documentation. No Quiet MD source code was copied.
