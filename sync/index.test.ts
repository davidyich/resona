import { strict as assert } from 'node:assert'
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { test } from 'node:test'
import { Envelope } from './crypto'
import { Vault } from '../desktop/vault'
import { entry, type Topic } from '../desktop/domain'
import {
  checkConnection,
  readArchive,
  synchronize,
  type SyncItem,
  type SyncState,
  type SyncStore,
} from './index'

const first = 'd483650d-9669-4c62-8f02-d0482bb09e98'
const name = 'mic-000001.flac'
const options = {
  repo: 'owner/archive',
  token: 'github_pat_mock',
  encrypted: true,
  passphrase: 'test phrase',
  audio: true,
}
const noop = () => {}

class Device implements SyncStore {
  settings?: SyncStore['settings']
  readonly items = new Map<string, SyncItem>()
  readonly audio = new Map<string, Map<string, Buffer>>()
  readonly state = new Map<string, SyncState>()

  async list() {
    return [...this.items.values()].map((item) => structuredClone(item))
  }
  async put(item: SyncItem, expected?: SyncItem | null) {
    if (expected !== undefined) assert.deepEqual(this.items.get(item.id) ?? null, expected)
    this.items.set(item.id, structuredClone(item))
  }
  async listAudio(id: string) {
    return [...(this.audio.get(id)?.keys() ?? [])]
  }
  async readAudio(id: string, file: string) {
    return this.audio.get(id)!.get(file)!
  }
  async writeAudio(id: string, file: string, bytes: Buffer) {
    if (!this.audio.has(id)) this.audio.set(id, new Map())
    this.audio.get(id)!.set(file, Buffer.from(bytes))
  }
  async readState(repo: string) {
    return this.state.get(repo)
  }
  async writeState(repo: string, state: SyncState) {
    this.state.set(repo, structuredClone(state))
  }
}

function github(algorithm = 'sha1') {
  const sha = (kind: string, bytes: Buffer) =>
    createHash(algorithm).update(`${kind} ${bytes.length}\0`).update(bytes).digest('hex')
  const objects = new Map<string, Buffer>()
  const trees = new Map<string, Record<string, string>>()
  const commits = new Map<string, { tree: { sha: string }; parent?: string }>()
  let head: string | undefined
  let privateRepo = true
  let updates = 0
  let races = 0

  const response = (value: unknown, status = 200) => Response.json(value, { status })
  const putTree = (paths: Record<string, string>) => {
    const id = sha('tree', Buffer.from(JSON.stringify(paths)))
    trees.set(id, paths)
    return id
  }
  const makeCommit = (tree: string, parent?: string) => {
    const commit = { tree: { sha: tree }, parent }
    const id = sha('commit', Buffer.from(JSON.stringify(commit)))
    commits.set(id, commit)
    return id
  }

  const fetch: typeof globalThis.fetch = async (input, init) => {
    const url = new URL(String(input))
    assert.equal(url.origin, 'https://api.github.com')
    assert.equal(new Headers(init?.headers).get('Authorization'), 'Bearer github_pat_mock')
    assert.equal(init?.redirect, 'error')
    const path = url.pathname.replace('/repos/owner/archive', '')
    const method = init?.method
    if (method !== 'GET') {
      assert(privateRepo, 'public repositories must never receive writes')
      updates++
    }
    const body = init?.body ? JSON.parse(String(init.body)) : undefined
    if (path === '')
      return response({
        id: 1,
        private: privateRepo,
        visibility: privateRepo ? 'private' : 'public',
        default_branch: 'main',
      })
    if (path === '/branches') return response(head ? [{ name: 'main' }] : [])
    if (path === '/contents/.resona-sync-init' && method === 'PUT') {
      if (head) return response(null, 422)
      head = makeCommit(putTree({}))
      return response({}, 201)
    }
    if (path === '/git/ref/heads/main')
      return head ? response({ object: { sha: head } }) : response(null, 409)
    if (path === '/git/refs/heads/main' && method === 'PATCH') {
      assert.equal(body.force, false)
      if (commits.get(body.sha)?.parent !== head) {
        races++
        return response(null, 422)
      }
      head = body.sha
      return response({ object: { sha: head } })
    }
    if (path === '/git/blobs' && method === 'POST') {
      const bytes = Buffer.from(body.content, 'base64')
      const id = sha('blob', bytes)
      objects.set(id, bytes)
      return response({ sha: id }, 201)
    }
    if (path === '/git/trees' && method === 'POST') {
      const paths = { ...trees.get(body.base_tree) }
      for (const { path, sha } of body.tree) paths[path] = sha
      return response({ sha: putTree(paths) }, 201)
    }
    if (path === '/git/commits' && method === 'POST') {
      const [parent] = body.parents
      return response({ sha: makeCommit(body.tree, parent) }, 201)
    }
    const id = path.split('/').at(-1)!
    if (path.startsWith('/git/blobs/')) {
      const bytes = objects.get(id)!
      return response({ content: bytes.toString('base64'), encoding: 'base64', size: bytes.length })
    }
    if (path.startsWith('/git/trees/')) {
      const tree = Object.entries(trees.get(id)!).map(([path, sha]) => ({ path, sha, type: 'blob' }))
      return response({ tree, truncated: false })
    }
    if (path.startsWith('/git/commits/')) return response(commits.get(id))
    throw new Error(`Unexpected request ${method} ${path}`)
  }
  return {
    fetch,
    objects,
    writes: () => updates,
    races: () => races,
    makePublic: () => {
      privateRepo = false
    },
  }
}

test('two devices converge after concurrent edits, audio and a deletion', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const a = new Device()
  const b = new Device()
  const original = {
    id: first,
    updatedAt: 1,
    notes: 'confidential original',
    segments: [],
    objects: [],
    tracks: [name],
  }
  await a.put(original)
  await a.writeAudio(first, name, Buffer.from('audio from the recorder'))
  assert.deepEqual(await synchronize(options, a, noop), { pulled: 0, pushed: 1 })
  assert.deepEqual(await synchronize(options, b, noop), { pulled: 1, pushed: 0 })
  assert.deepEqual(await b.list(), [original])
  assert.deepEqual(await b.readAudio(first, name), await a.readAudio(first, name))
  for (const blob of remote.objects.values()) {
    assert(!blob.includes(original.notes))
    assert(!blob.includes('audio from the recorder'))
    assert(!blob.includes(first))
  }

  await a.put({ ...original, updatedAt: 2, notes: 'first edit' })
  await b.put({ ...original, updatedAt: 2, notes: 'second edit' })
  await Promise.all([synchronize(options, a, noop), synchronize(options, b, noop)])
  assert(remote.races() > 0)
  await synchronize(options, a, noop)
  await synchronize(options, b, noop)
  const items = await a.list()
  assert.equal(items.length, 2)
  assert.deepEqual(a.items, b.items)
  assert.deepEqual(items.map((item) => item.notes).sort(), ['first edit', 'second edit'])
  const conflict = items.find((item) => item.syncConflictOf === first)!
  assert(conflict)
  assert.deepEqual(await a.readAudio(conflict.id, name), await a.readAudio(first, name))

  const main = a.items.get(first)!
  await a.put({ ...main, updatedAt: 3, deleted: true })
  await b.put({ ...main, updatedAt: 4, notes: 'edited before deletion arrived' })
  await synchronize(options, a, noop)
  await synchronize(options, b, noop)
  await synchronize(options, a, noop)
  assert.deepEqual(a.items, b.items)
  assert.equal(a.items.get(first)?.deleted, true)
  assert(
    (await a.list()).some(
      (item) => item.syncConflictOf === first && item.notes === 'edited before deletion arrived',
    ),
  )
  assert.deepEqual(await synchronize(options, b, noop), { pulled: 0, pushed: 0 })

  const writes = remote.writes()
  await assert.rejects(
    synchronize({ ...options, passphrase: 'wrong phrase' }, b, noop),
    /Неверный пароль Resona/,
  )
  remote.makePublic()
  await assert.rejects(synchronize(options, b, noop), /приватный репозиторий/)
  assert.equal(remote.writes(), writes)
})

test('plaintext, optional audio, and two different chunks sharing a name', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const a = new Device()
  const b = new Device()
  const item = { id: first, updatedAt: 1, notes: 'plain text note', tracks: [name] }
  const plain = { ...options, encrypted: false, passphrase: '', audio: false }
  await a.put(item)
  await a.writeAudio(first, name, Buffer.from('first chunk'))
  await synchronize(plain, a, noop)
  await synchronize(plain, b, noop)
  assert.deepEqual(await b.listAudio(first), [])
  assert([...remote.objects.values()].some((bytes) => bytes.includes('plain text note')))
  assert(![...remote.objects.values()].some((bytes) => bytes.includes('first chunk')))

  await b.writeAudio(first, name, Buffer.from('second chunk'))
  await synchronize({ ...plain, audio: true }, a, noop)
  await synchronize({ ...plain, audio: true }, b, noop)
  await synchronize({ ...plain, audio: true }, a, noop)
  await synchronize({ ...plain, audio: true }, b, noop)
  assert.deepEqual(a.items, b.items)
  assert.deepEqual(a.audio, b.audio)
  assert.equal(a.items.size, 2)
  assert.deepEqual([...a.audio.values()].map((files) => files.get(name)?.toString()).sort(), [
    'first chunk',
    'second chunk',
  ])
  await assert.rejects(synchronize(options, b, noop), /Режим шифрования/)
})

test('connection check reads a private SHA-256 repository without a mutation', async (t) => {
  const remote = github('sha256')
  t.mock.method(globalThis, 'fetch', remote.fetch)
  assert.match(await checkConnection(options), /Репозиторий пока пуст/)
  assert.equal(remote.writes(), 0)

  const device = new Device()
  await device.put({ id: first, updatedAt: 1, notes: 'test' })
  await synchronize(options, device, noop)
  assert([...remote.objects.keys()].every((id) => id.length === 64))
  const writes = remote.writes()
  assert.match(await checkConnection(options), /Пароль Resona подошёл/)
  await assert.rejects(checkConnection({ ...options, passphrase: 'wrong' }), /Неверный пароль Resona/)
  await assert.rejects(checkConnection({ ...options, encrypted: false }), /Архив Resona зашифрован/)
  remote.makePublic()
  await assert.rejects(checkConnection(options), /приватный репозиторий/)
  assert.equal(remote.writes(), writes)
})

test('the offline CLI reads SHA-256 Git objects and verifies encrypted audio', async () => {
  const cwd = mkdtempSync(join(tmpdir(), 'resona-reader-'))
  try {
    const git = (args: string[], input?: string | Buffer) =>
      execFileSync('git', args, { cwd, input }).toString().trim()
    git(['init', '--quiet', '--object-format=sha256'])
    const envelope = await Envelope.open(true, options.passphrase)
    const audio = Buffer.from('local test audio')
    const audioHash = createHash('sha256').update(audio).digest('hex')
    const blob = (bytes: Buffer) => git(['hash-object', '-w', '--stdin'], bytes)
    const audioSha = blob(envelope.pack(audio, 'audio'))
    assert.equal(audioSha.length, 64)
    const item = { id: first, updatedAt: 1, notes: 'offline sample' }
    const archivedObject = {
      entryId: first,
      object: { id: 'deleted-task', type: 'task', title: 'Archived task' },
      deletedAt: 2,
    }
    const manifestSha = blob(
      envelope.pack(
        Buffer.from(
          JSON.stringify({
            version: 1,
            objectArchive: [archivedObject],
            items: [[item, [[name, audioHash, audioSha]]]],
          }),
        ),
        'manifest',
      ),
    )
    const objects = git(['mktree'], `100644 blob ${audioSha}\t${audioSha}\n`)
    const tree = git(
      ['mktree'],
      `100644 blob ${manifestSha}\t.resona-sync-v1\n040000 tree ${objects}\t.resona-sync-objects\n`,
    )
    const actor = 'Fixture <fixture@example.invalid> 1700000000 +0000'
    const commit = git(
      ['hash-object', '-w', '-t', 'commit', '--stdin'],
      `tree ${tree}\nauthor ${actor}\ncommitter ${actor}\n\nFixture\n`,
    )
    const cli = fileURLToPath(new URL('./read.mjs', import.meta.url))
    const read = (args: string[]) =>
      execFileSync(process.execPath, [cli, '--repo', cwd, '--ref', commit, '--id', first, ...args], {
        env: { ...process.env, RESONA_PASSPHRASE: options.passphrase },
      })
    assert.deepEqual(JSON.parse(read([]).toString()), item)
    assert.deepEqual(read(['--audio', name]), audio)
    assert.deepEqual(JSON.parse(read(['--archived-objects']).toString()), [archivedObject])
  } finally {
    rmSync(cwd, { recursive: true, force: true })
  }
})

test('setup restores a large archive, preserves metadata and supports later two-way sync', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const a = new Device()
  for (let i = 0; i < 250; i++) {
    const id = `d483650d-9669-4c62-8f02-${String(i).padStart(12, '0')}`
    await a.put({
      id,
      updatedAt: i,
      notes: `Meeting ${i}`,
      tasks: [{ id: 'task', title: 'Follow up', done: true, dueAt: 123, assignee: 'Alex' }],
      segments: [{ text: 'transcript' }],
      objects: [{ type: 'task', checked: false }],
    })
    if (i < 3) await a.writeAudio(id, name, Buffer.from(`audio ${i}`))
  }
  await synchronize(options, a, noop, 'new')
  const writes = remote.writes()
  const b = new Device()
  const messages: string[] = []
  assert.deepEqual(await synchronize(options, b, (message) => messages.push(message), 'existing'), {
    pulled: 250,
    pushed: 0,
  })
  assert.deepEqual(b.items, a.items)
  assert.deepEqual(b.audio, a.audio)
  assert(messages.includes('Восстанавливаем записи из GitHub · записей: 250/250'))
  assert(messages.length < 15)
  assert.equal(remote.writes(), writes)
  const c = new Device()
  await synchronize({ ...options, audio: false }, c, noop, 'existing')
  assert.deepEqual(c.items, a.items)
  assert.equal(c.audio.size, 0)
  assert.equal(remote.writes(), writes)
  const item = [...b.items.values()][0]
  await b.put({ ...item, updatedAt: 1000, notes: 'Edited on second device' })
  assert.equal((await synchronize(options, b, noop)).pushed, 1)
  await synchronize(options, a, noop)
  assert.deepEqual(a.items, b.items)
})

test('setup rejects absent archives and wrong phrases, then safely merges local work', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  await assert.rejects(synchronize(options, new Device(), noop, 'existing'), /нет архива Resona/)
  assert.equal(remote.writes(), 0)
  const a = new Device()
  await a.put({ id: first, updatedAt: 1, notes: 'archive' })
  await synchronize(options, a, noop, 'new')
  const writes = remote.writes()
  const b = new Device()
  await assert.rejects(
    synchronize({ ...options, passphrase: 'wrong' }, b, noop, 'existing'),
    /Неверный пароль Resona/,
  )
  assert.equal(b.items.size, 0)
  await b.put({ id: first, updatedAt: 2, notes: 'local work' })
  await synchronize(options, b, noop, 'existing')
  assert.deepEqual([...b.items.values()].map((item) => item.notes).sort(), ['archive', 'local work'])
  const afterMerge = remote.writes()
  await assert.rejects(synchronize(options, new Device(), noop, 'new'), /уже есть архив/)
  assert.equal(remote.writes(), afterMerge)
})

test('restore retries a partial download without overwriting local work or writing upstream', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const a = new Device()
  const second = 'd483650d-9669-4c62-8f02-d0482bb09e99'
  for (const id of [first, second]) {
    await a.put({ id, updatedAt: 1, notes: id })
    await a.writeAudio(id, name, Buffer.from(id))
  }
  await synchronize(options, a, noop, 'new')
  const writes = remote.writes()
  const b = new Device()
  const put = b.put.bind(b)
  let calls = 0
  b.put = async (...args) => {
    if (++calls === 2) throw new Error('device interrupted')
    await put(...args)
  }
  await assert.rejects(synchronize(options, b, noop, 'existing'), /device interrupted/)
  assert.equal(b.items.size, 1)
  assert.equal(b.state.size, 0)
  b.put = put
  assert.deepEqual(await synchronize(options, b, noop, 'existing'), { pulled: 1, pushed: 0 })
  assert.deepEqual(b.items, a.items)
  assert.deepEqual(b.audio, a.audio)
  assert.equal(remote.writes(), writes)
})

test('new setup can initialize an empty archive and existing setup keeps it read-only', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  await synchronize(options, new Device(), noop, 'new')
  const writes = remote.writes()
  assert(writes > 0)
  assert.deepEqual(await synchronize(options, new Device(), noop, 'existing'), { pulled: 0, pushed: 0 })
  assert.equal(remote.writes(), writes)
})

test('restore protects orphan audio left on a device before any record was saved', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const a = new Device()
  await a.put({ id: first, updatedAt: 1 })
  await a.writeAudio(first, name, Buffer.from('archive audio'))
  await synchronize(options, a, noop, 'new')
  const writes = remote.writes()
  const b = new Device()
  await b.writeAudio(first, name, Buffer.from('local audio'))
  await assert.rejects(synchronize(options, b, noop, 'existing'), /Локальное аудио отличается/)
  assert.equal((await b.readAudio(first, name)).toString(), 'local audio')
  assert.equal(b.items.size, 0)
  assert.equal(remote.writes(), writes)
})

test('existing setup unites disjoint libraries and preserves colliding audio', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const a = new Device()
  const b = new Device()
  const second = 'd483650d-9669-4c62-8f02-d0482bb09e99'
  await a.put({ id: first, updatedAt: 1, notes: 'same metadata' })
  await a.writeAudio(first, name, Buffer.from('archive chunk'))
  await synchronize(options, a, noop, 'new')
  await b.put({ id: first, updatedAt: 1, notes: 'same metadata' })
  await b.writeAudio(first, name, Buffer.from('local chunk'))
  await b.put({ id: second, updatedAt: 1, notes: 'local only' })
  await synchronize(options, b, noop, 'existing')
  await synchronize(options, a, noop)
  assert.deepEqual(a.items, b.items)
  assert.equal(b.items.size, 3)
  assert.deepEqual([...b.audio.values()].map((files) => files.get(name)?.toString()).sort(), [
    'archive chunk',
    'local chunk',
  ])
  assert.deepEqual(await synchronize(options, b, noop), { pulled: 0, pushed: 0 })
})

test('existing setup uploads local recordings to an initialized empty archive', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  await synchronize(options, new Device(), noop, 'new')
  const b = new Device()
  await b.put({ id: first, updatedAt: 1, notes: 'local only' })
  assert.deepEqual(await synchronize(options, b, noop, 'existing'), { pulled: 0, pushed: 1 })
  const c = new Device()
  await synchronize(options, c, noop, 'existing')
  assert.deepEqual(c.items, b.items)
})

test('removed objects stay archived across stale devices, conflicts and new connections', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const a = new Device()
  const b = new Device()
  const object = {
    id: 'task-1',
    type: 'task',
    title: 'Private task',
    done: false,
    description: 'Private description',
  }
  const other = { id: 'task-2', type: 'task', title: 'Keep this task' }
  const item = { id: first, updatedAt: 1, notes: 'Keep recording', objects: [object, other] }
  await a.put(item)
  await synchronize(options, a, noop, 'new')
  await synchronize(options, b, noop, 'existing')
  await a.put({
    ...item,
    updatedAt: 2,
    objects: [other],
    syncDeletedObjects: [{ object, deletedAt: 2 }],
  })
  await synchronize(options, a, noop)
  await b.put({
    ...item,
    updatedAt: 3,
    notes: 'Concurrent recording edit',
    objects: [{ ...object, title: 'Offline task edit' }, other],
  })
  await synchronize(options, b, noop)
  await synchronize(options, a, noop)
  assert.deepEqual(a.items, b.items)
  for (const entry of a.items.values()) {
    assert(!entry.deleted)
    assert.deepEqual(entry.objects, [other])
  }
  const c = new Device()
  await c.put(item)
  await synchronize(options, c, noop, 'existing')
  assert(
    [...c.items.values()].every(
      (entry) => !(entry.objects as (typeof object)[]).some((o) => o.id === object.id),
    ),
  )
  const lastManifest = [...remote.objects.values()]
    .filter((bytes) => Envelope.isEncrypted(bytes))
    .at(-1)!
  const archive = await readArchive(lastManifest, options.passphrase)
  assert.deepEqual(archive.archivedObjects.map((entry) => entry.object.title).sort(), [
    'Offline task edit',
    'Private task',
  ])
  for (const bytes of remote.objects.values()) assert(!bytes.includes('Private description'))
  const writes = remote.writes()
  assert.deepEqual(await synchronize(options, c, noop), { pulled: 0, pushed: 0 })
  assert.equal(remote.writes(), writes)
})

test('removed standalone objects do not return through stale edits', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const a = new Device()
  const b = new Device()
  const object = { id: 'object-1', type: 'fact', title: 'Keep archived' }
  const item = { id: first, updatedAt: 1, objectRecord: true, objects: [object] }
  await a.put(item)
  await synchronize(options, a, noop, 'new')
  await synchronize(options, b, noop, 'existing')
  await a.put({
    id: first,
    updatedAt: 2,
    deleted: true,
    objectRecord: true,
    syncDeletedObjects: [{ object, deletedAt: 2 }],
  })
  await synchronize(options, a, noop)
  await b.put({ ...item, updatedAt: 3, objects: [{ ...object, title: 'Offline edit' }] })
  await synchronize(options, b, noop)
  assert([...b.items.values()].every((entry) => entry.deleted))
  const archive = await readArchive([...remote.objects.values()].at(-1)!, options.passphrase)
  assert.deepEqual(archive.archivedObjects.map((entry) => entry.object.title).sort(), [
    'Keep archived',
    'Offline edit',
  ])
})

test('real encrypted vaults merge existing libraries, archive removed tasks and retain all audio over repeated syncs', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const root = mkdtempSync(join(tmpdir(), 'resona-sync-vaults-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const keychain = {
    isAsyncEncryptionAvailable: async () => true,
    encryptStringAsync: async (value: string) => Buffer.from(value),
    decryptStringAsync: async (value: Buffer) => ({ result: value.toString(), shouldReEncrypt: false }),
  }
  const a = await Vault.open(join(root, 'a'), keychain)
  let b = await Vault.open(join(root, 'b'), keychain)
  const task: Topic = { id: 'task-shared', type: 'task', title: 'Follow up', at: 0 }
  const original = a.put({
    ...entry('meeting', 'First device', 'fixture'),
    status: 'ready',
    objects: [task],
  })
  const local = b.put({
    ...entry('meeting', 'Second device', 'fixture'),
    status: 'ready',
    objects: [{ ...task, id: 'task-other-occurrence' }],
  })
  const firstAudio = Buffer.from('synthetic audio first device')
  const secondAudio = Buffer.from('synthetic audio second device')
  a.audio(original.id, name, firstAudio)
  b.audio(local.id, name, secondAudio)
  await synchronize(options, a.store(), noop, 'new')
  await synchronize(options, b.store(), noop, 'existing')
  await synchronize(options, a.store(), noop)
  assert.equal(a.all().length, 2)
  assert.equal(b.all().length, 2)
  a.update(original.id, { objects: [] })
  b.update(original.id, {
    notes: 'Offline recording edit',
    objects: [{ ...task, title: 'Offline task edit' }],
  })
  await synchronize(options, a.store(), noop)
  await synchronize(options, b.store(), noop)
  await synchronize(options, a.store(), noop)
  b = await Vault.open(join(root, 'b'), keychain)
  for (let round = 0; round < 3; round++) {
    await synchronize(options, b.store(), noop)
    await synchronize(options, a.store(), noop)
  }
  const byId = (left: SyncItem, right: SyncItem) => left.id.localeCompare(right.id)
  assert.deepEqual((await a.store().list()).sort(byId), (await b.store().list()).sort(byId))
  assert(a.all().every((item) => !item.objects.some((object) => object.id === task.id)))
  assert.equal(a.get(local.id).objects[0].id, 'task-other-occurrence')
  for (const vault of [a, b]) {
    assert.deepEqual(vault.audio(original.id, name), firstAudio)
    assert.deepEqual(vault.audio(local.id, name), secondAudio)
    for (const copy of vault.all().filter((item) => item.syncConflictOf === original.id))
      assert.deepEqual(vault.audio(copy.id, name), firstAudio)
  }
  const archive = await readArchive([...remote.objects.values()].at(-1)!, options.passphrase)
  assert.deepEqual(archive.archivedObjects.map((snapshot) => snapshot.object.title).sort(), [
    'Follow up',
    'Offline task edit',
  ])
  const writes = remote.writes()
  await synchronize(options, a.store(), noop)
  await synchronize(options, b.store(), noop)
  assert.equal(remote.writes(), writes)
})

for (const encrypted of [false, true]) {
  test(`settings merge and CAS with three clients (${encrypted ? 'encrypted' : 'open'})`, async (t) => {
    const remote = github()
    t.mock.method(globalThis, 'fetch', remote.fetch)
    const devices = [new Device(), new Device(), new Device()]
    const values: Record<string, unknown>[] = [{ language: 'en', theme: 'light' }, {}, {}]
    devices.forEach((device, index) => {
      device.settings = {
        read: () => structuredClone(values[index]),
        sanitize: (input) =>
          Object.fromEntries(
            Object.entries(input).filter(([key]) => ['language', 'theme'].includes(key)),
          ),
        apply: (next, expected) => {
          assert.deepEqual(values[index], expected)
          values[index] = structuredClone(next)
        },
      }
    })
    const config = { ...options, encrypted }
    assert.deepEqual(await synchronize(config, devices[0], noop, 'new'), { pulled: 0, pushed: 0 })
    await synchronize(config, devices[1], noop, 'existing')
    await synchronize(config, devices[2], noop, 'existing')
    values[0].language = 'ru'
    values[1].theme = 'dark'
    values[2].language = 'de'
    await Promise.all(devices.map((device) => synchronize(config, device, noop)))
    for (const device of devices) await synchronize(config, device, noop)
    assert.deepEqual(values[0], values[1])
    assert.deepEqual(values[1], values[2])
    assert.equal(values[0].theme, 'dark')
    assert(['ru', 'de'].includes(String(values[0].language)))
    const writes = remote.writes()
    for (const device of devices)
      assert.deepEqual(await synchronize(config, device, noop), { pulled: 0, pushed: 0 })
    assert.equal(remote.writes(), writes)
  })
}

test('three vaults sync configuration without credentials, local permissions or stale writes', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const root = mkdtempSync(join(tmpdir(), 'resona-settings-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const keys = {
    isAsyncEncryptionAvailable: async () => true,
    encryptStringAsync: async (text: string) => Buffer.from(text),
    decryptStringAsync: async (bytes: Buffer) => ({ result: bytes.toString(), shouldReEncrypt: false }),
  }
  const open = (name: string) => Vault.open(join(root, name), keys)
  const [a, b, c] = await Promise.all(['a', 'b', 'c'].map(open))
  const config = { ...options, encrypted: false, audio: false }
  const run = (v: Vault, mode?: 'new' | 'existing') => synchronize(config, v.store(), noop, mode)
  const marker = 'DONOTSYNC'
  const secret = {
    openai: marker + '-api',
    openrouter: marker + '-router',
    polza: marker + '-polza',
    deepseek: marker + '-deep',
    token: marker + '-token',
    passphrase: marker + '-phrase',
  }
  const style = {
    key: 'custom:team',
    name: 'Team',
    description: 'Groups responsible for delivery',
    icon: 'User',
    color: 'pink' as const,
    keys: secret,
  }
  a.settings({
    ...a.prefs,
    keys: secret,
    hotkey: 'Fn',
    micId: marker + '-mic',
    repo: marker + '/test',
    cliEnabled: true,
    uiLanguage: 'ru',
    showTasks: false,
    showObjects: true,
    theme: 'dark',
    activeDevice: marker,
    sectionOrder: [...a.prefs.sectionOrder].reverse(),
    dictation: 'gigaam4',
    meeting: 'gigaam4',
    dictationChosen: true,
    language: 'ru',
    topicStyles: [style],
    excludedAnalysisTypes: ['person', 'custom:team'],
    analysisPrompt: 'Decisions',
    cleanupPrompt: 'Spelling',
    summaryPrompt: 'Summary',
    autoIndex: true,
    dictationCleanup: true,
    assistantEnabled: true,
    schedules: {
      ...a.prefs.schedules,
      daily: {
        ...a.prefs.schedules.daily,
        prompt: 'Daily',
        model: 'summary',
        enabled: true,
        since: 123,
      },
    },
    assistantProvider: 'deepseek',
    assistantModels: { ...a.prefs.assistantModels, deepseek: 'chat-fixture' },
    assistantModel: 'chat-fixture',
  } as typeof a.prefs)
  b.settings({
    ...b.prefs,
    keys: { ...b.prefs.keys, openai: 'local-b' },
    hotkey: 'Control+Meta',
    micId: 'mic-b',
  })
  await run(a, 'new')
  await Promise.all([run(b, 'existing'), run(c, 'existing')])
  for (const v of [b, c]) {
    assert.equal(v.prefs.showObjects, true)
    assert.equal(v.prefs.showTasks, false)
    assert.deepEqual(v.prefs.sectionOrder, a.prefs.sectionOrder)
    assert.equal(v.prefs.dictation, 'gigaam4')
    assert.equal(v.prefs.meeting, 'gigaam4')
    assert.equal(v.prefs.analysisPrompt, 'Decisions')
    assert.equal(v.prefs.topicStyles[0].description, 'Groups responsible for delivery')
    assert.equal(v.prefs.cleanupPrompt, 'Spelling')
    assert.equal(v.prefs.summaryPrompt, 'Summary')
    assert.equal(v.prefs.assistantModel, 'chat-fixture')
    assert.equal(v.prefs.schedules.daily.prompt, 'Daily')
    assert.equal(v.prefs.schedules.daily.enabled, false)
    assert.equal(v.prefs.cliEnabled, false)
    assert.equal(v.prefs.repo, '')
    assert.equal(v.prefs.autoIndex, true)
    assert.equal(v.prefs.dictationCleanup, true)
    assert.equal(v.prefs.keys.token, '')
    assert(!JSON.stringify(v.prefs).includes(marker))
  }
  assert.equal(c.prefs.keys.openai, '')
  assert.equal(b.prefs.keys.openai, 'local-b')
  assert.equal(b.prefs.micId, 'mic-b')
  assert.equal(b.prefs.hotkey, 'Control+Meta')
  a.settings({
    ...a.prefs,
    models: { ...a.prefs.models, openai: 'custom-a' },
    excludedAnalysisTypes: ['person', 'term', 'custom:team'],
  })
  b.settings({
    ...b.prefs,
    models: { ...b.prefs.models, deepseek: 'custom-b' },
    excludedAnalysisTypes: ['custom:team'],
  })
  c.settings({ ...c.prefs, analysisPrompt: 'Final decisions' })
  await Promise.all([run(a), run(b), run(c)])
  await Promise.all([run(a), run(b), run(c)])
  for (const v of [a, b, c, await open('c')]) {
    assert.equal(v.prefs.models.openai, 'custom-a')
    assert.equal(v.prefs.models.deepseek, 'custom-b')
    assert.equal(v.prefs.analysisPrompt, 'Final decisions')
    assert.deepEqual([...v.prefs.excludedAnalysisTypes].sort(), ['custom:team', 'term'])
  }
  const writes = remote.writes()
  b.settings({ ...b.prefs, keys: { ...b.prefs.keys, openai: marker + '-changed' } })
  await Promise.all([run(a), run(b), run(c)])
  assert.equal(remote.writes(), writes)
  for (const bytes of remote.objects.values()) {
    const archived = bytes.toString()
    assert(!archived.includes(marker))
    assert(!archived.includes('local-b'))
    assert(!archived.includes('"keys"'))
    assert(!archived.includes('"token"'))
  }
})

test('old manifests remain read-only during setup, and the next regular sync adds settings', async (t) => {
  const remote = github()
  t.mock.method(globalThis, 'fetch', remote.fetch)
  const config = { ...options, encrypted: false, audio: false }
  const legacy = new Device()
  await synchronize(config, legacy, noop, 'new')
  const writes = remote.writes()
  const current = new Device()
  current.settings = { read: () => ({ showTasks: false }), sanitize: (input) => input, apply: () => {} }
  await synchronize(config, current, noop, 'existing')
  assert.equal(remote.writes(), writes)
  await synchronize(config, current, noop)
  assert(remote.writes() > writes)
  const again = remote.writes()
  await synchronize(config, current, noop)
  assert.equal(remote.writes(), again)
})
