# Resona sync through GitHub

**English** · [Русский](README.ru.md)

On every device, configure the same private repository as `owner/name` and a fine-grained PAT scoped to that repository with **Contents: Read and write** permission. The app checks repository privacy before each write, sends the token only to the `api.github.com` API, and rejects redirects.

By default, the library manifest and audio are encrypted with AES-256-GCM. Use the same archive password on every device. New archives can share the generated local library password. Existing archives keep their original password. The key is derived using scrypt and a random repository salt. Plaintext mode stores data in GitHub as-is. The mode is selected on the first export and fixed for that archive. Changing the mode or passphrase requires a new repository. Git history still reveals the timing, sizes, and number of encrypted objects.

Attached copies and thumbnails stay on the device where you added them. Library encryption covers them. GitHub sync includes the notes, links and file details, including filenames. File contents stay local even when audio sync is on.

The default branch contains the `.resona-sync-v1` manifest and `.resona-sync-objects/` objects. Resona creates separate commits and checks that the branch can be updated without rewriting history. On a race, sync retries from the new branch tip. The first export initializes an empty repository. Branch protection must allow direct API writes.

## Connecting another device

Choose **Existing archive**, enter the same repository and archive password, and a token with write access. The first sync combines both libraries. An empty local library receives the archive; an initialized empty archive receives local recordings. Unrelated records are added on both sides. Divergent metadata or audio are preserved as separate records using the conflict rules below. A missing record never means deletion. Existing mode requires a Resona manifest; **New archive** refuses to replace one. A connection check only verifies access and the key; connecting and syncing can upload local work.

Record-level changes are compared with the local record revision from the last successful sync. Concurrent edits are kept as two records: one retains the original UUID, and the other receives a deterministic UUID and a `syncConflictOf` field. If a deletion and an edit happen concurrently, the original UUID stays deleted and the edited version is preserved in a conflict copy. Deletion is propagated as a record with `deleted: true`, so previously saved versions and audio remain in GitHub history. A record missing from one device does not, by itself, delete it.

Audio is transferred only when enabled. Each FLAC chunk must be no larger than 6 MiB. If filenames collide but their contents differ, both versions are preserved under different record identifiers. The manifest must fit within GitHub's 100 MiB file limit.

`SyncStore` saves base revisions locally under the repository's immutable numeric ID. On `put(item, expected)`, the store atomically checks the previous record state and rejects the write if it differs. `expected === null` means that the record does not exist yet. The store writes audio independently of metadata availability and, when needed, replaces a chunk after preserving a conflict copy.

## Removed objects and tasks

Deleting an object from a recording archives that occurrence and keeps the recording and audio. Deleting a standalone object card archives its objects and keeps its recording tombstone. Other occurrences with their own source recording or object ID are unaffected. Whole-recording deletion retains its existing behavior.

The optional `objectArchive` array in `.resona-sync-v1` contains snapshots with `entryId`, `object` (including its original ID), and `deletedAt`. Snapshots are deduplicated by source recording and full object contents. Deletion markers also remain in `syncDeletedObjects` on the source record. A stale device or a conflict copy cannot put the removed object back; any divergent object contents are added to the archive. This archive uses the manifest's encryption and key, adds no audio uploads, and does not create one file or request per deleted object. Archived objects are excluded from active objects and tasks.

Existing version 1 archives without these optional fields remain readable. Object deletion tracking starts with deletions made in this version. All devices should use a current Resona version for this behavior: older clients do not enforce object tombstones. Historical Git commits remain available; the archive is retained and has no automatic purge or restore UI.

## Connection check

The connection test only makes GET requests. It checks that the repository is private, that the token can read its contents, and that the storage mode matches the Resona setting. For an encrypted archive, Resona verifies the passphrase by opening the manifest locally. In an empty repository, the test confirms read access; the passphrase can be verified after the first sync.

GitHub reports when the repository is archived or the account has no write access. For a fine-grained PAT, a successful authenticated read does not by itself prove write permission. Grant **Contents: Read and write** for sync. [GitHub permissions for listing branches](https://docs.github.com/en/rest/branches/branches#list-branches)

## Reading an archive with a local agent

Give the agent the directory of an up-to-date local clone of the private repository and provide the encryption passphrase separately. The agent does not need a GitHub token. The tool uses only objects already available in the clone and does not update it. It reads `HEAD` by default. Clones using Git SHA-1 and SHA-256 object IDs are supported.

Run from the Resona source directory with Node.js 22.18 or newer. In these examples, `./library-clone` is a placeholder for your clone directory:

```sh
node sync/read.mjs --repo ./library-clone
node sync/read.mjs --repo ./library-clone --ref origin/main --id UUID
node sync/read.mjs --repo ./library-clone --archived-objects
node sync/read.mjs --repo ./library-clone --archived-objects --id UUID
node sync/read.mjs --repo ./library-clone --id UUID --audio mic-000001.flac > chunk.flac
```

The command writes JSON to stdout. `--archived-objects` lists removed object snapshots; an optional `--id` filters them by source recording ID. With `--audio`, it writes FLAC bytes to stdout instead. A plaintext archive needs no passphrase. For an encrypted archive, pass `RESONA_PASSPHRASE` through the process environment or enter the passphrase in the terminal without echo. The tool does not write the secret to disk. Its output contains decrypted archive data.
