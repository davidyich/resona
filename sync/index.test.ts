import { strict as assert } from 'node:assert'
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { test } from 'node:test'
import { Envelope } from './crypto'
import { checkConnection, synchronize, type SyncItem, type SyncState, type SyncStore } from './index'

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
    /Неверная фраза/,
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
  assert.match(await checkConnection(options), /Фраза шифрования подошла/)
  await assert.rejects(checkConnection({ ...options, passphrase: 'wrong' }), /Неверная фраза/)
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
    const manifestSha = blob(
      envelope.pack(
        Buffer.from(
          JSON.stringify({
            version: 1,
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

test('setup refuses absent archives, wrong phrases, local conflicts and existing new archives without writes', async (t) => {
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
    /Неверная фраза/,
  )
  assert.equal(b.items.size, 0)
  await b.put({ id: first, updatedAt: 2, notes: 'local work' })
  await assert.rejects(synchronize(options, b, noop, 'existing'), /Локальная библиотека отличается/)
  assert.equal(b.items.get(first)?.notes, 'local work')
  await assert.rejects(synchronize(options, new Device(), noop, 'new'), /уже есть архив/)
  assert.equal(remote.writes(), writes)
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
