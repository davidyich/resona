# Resona sync through GitHub

**English** · [Русский](README.ru.md)

On every device, configure the same private repository as `owner/name` and a fine-grained PAT scoped to that repository with **Contents: Read and write** permission. The app checks repository privacy before each write, sends the token only to the `api.github.com` API, and rejects redirects.

By default, the library manifest and audio are encrypted with AES-256-GCM. All devices need the same separate encryption passphrase. The key is derived using scrypt and a random repository salt. Plaintext mode stores data in GitHub as-is. The mode is selected on the first export and fixed for that archive. Changing the mode or passphrase requires a new repository. Git history still reveals the timing, sizes, and number of encrypted objects.

The default branch contains the `.resona-sync-v1` manifest and `.resona-sync-objects/` objects. Resona creates separate commits and checks that the branch can be updated without rewriting history. On a race, sync retries from the new branch tip. The first export initializes an empty repository. Branch protection must allow direct API writes.

Record-level changes are compared with the local record revision from the last successful sync. Concurrent edits are kept as two records: one retains the original UUID, and the other receives a deterministic UUID and a `syncConflictOf` field. If a deletion and an edit happen concurrently, the original UUID stays deleted and the edited version is preserved in a conflict copy. Deletion is propagated as a record with `deleted: true`, so previously saved versions and audio remain in GitHub history. A record missing from one device does not, by itself, delete it.

Audio is transferred only when enabled. Each FLAC chunk must be no larger than 6 MiB. If filenames collide but their contents differ, both versions are preserved under different record identifiers. The manifest must fit within GitHub's 100 MiB file limit.

`SyncStore` saves base revisions locally under the repository's immutable numeric ID. On `put(item, expected)`, the store atomically checks the previous record state and rejects the write if it differs. `expected === null` means that the record does not exist yet. The store writes audio independently of metadata availability and, when needed, replaces a chunk after preserving a conflict copy.

## Connection check

The connection test only makes GET requests. It checks that the repository is private, that the token can read its contents, and that the storage mode matches the Resona setting. For an encrypted archive, Resona verifies the passphrase by opening the manifest locally. In an empty repository, the test confirms read access; the passphrase can be verified after the first sync.

GitHub reports when the repository is archived or the account has no write access. For a fine-grained PAT, a successful authenticated read does not by itself prove write permission. Grant **Contents: Read and write** for sync. [GitHub permissions for listing branches](https://docs.github.com/en/rest/branches/branches#list-branches)

## Reading an archive with a local agent

Give the agent the directory of an up-to-date local clone of the private repository and provide the encryption passphrase separately. The agent does not need a GitHub token. The tool uses only objects already available in the clone and does not update it. It reads `HEAD` by default. Clones using Git SHA-1 and SHA-256 object IDs are supported.

Run from the Resona source directory with Node.js 22.18 or newer. In these examples, `./library-clone` is a placeholder for your clone directory:

```sh
node sync/read.mjs --repo ./library-clone
node sync/read.mjs --repo ./library-clone --ref origin/main --id UUID
node sync/read.mjs --repo ./library-clone --id UUID --audio mic-000001.flac > chunk.flac
```

The command writes JSON to stdout. With `--audio`, it writes FLAC bytes to stdout instead. A plaintext archive needs no passphrase. For an encrypted archive, pass `RESONA_PASSPHRASE` through the process environment or enter the passphrase in the terminal without echo. The tool does not write the secret to disk. Its output contains decrypted archive data.
