import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { createHash } from 'node:crypto'
import { test } from 'node:test'
import { transform } from 'esbuild'
import { Miniflare, convertV4MiniflareOptions } from 'miniflare'
import { Cloudflare } from '../cloudflare'
import { checkConnection, synchronize, type SyncItem, type SyncState, type SyncStore } from '../index'

const token = 'local-contract-token-never-used-outside-tests'
const otherToken = 'other-local-contract-token-never-used-outside-tests'
const origin = 'https://sync.example.test'
const options = {
  syncProvider: 'cloudflare' as const,
  syncEndpoint: origin,
  repo: 'one',
  token,
  encrypted: true,
  passphrase: 'fixture passphrase',
  audio: true,
}
const id = 'd483650d-9669-4c62-8f02-d0482bb09e98'
const audioName = 'mic-000001.flac'
const noop = () => {}
const blobId = (bytes: Buffer) =>
  createHash('sha256').update(`blob ${bytes.length}\0`).update(bytes).digest('hex')

class Device implements SyncStore {
  items = new Map<string, SyncItem>()
  audio = new Map<string, Map<string, Buffer>>()
  state = new Map<string, SyncState>()
  settings?: SyncStore['settings']
  async list() {
    return structuredClone([...this.items.values()])
  }
  async put(item: SyncItem, expected?: SyncItem | null) {
    if (expected !== undefined) assert.deepEqual(this.items.get(item.id) ?? null, expected)
    this.items.set(item.id, structuredClone(item))
  }
  async listAudio(id: string) {
    return [...(this.audio.get(id)?.keys() ?? [])]
  }
  async readAudio(id: string, name: string) {
    return this.audio.get(id)!.get(name)!
  }
  async writeAudio(id: string, name: string, bytes: Buffer) {
    if (!this.audio.has(id)) this.audio.set(id, new Map())
    this.audio.get(id)!.set(name, Buffer.from(bytes))
  }
  async readState(key: string) {
    return this.state.get(key)
  }
  async writeState(key: string, value: SyncState) {
    this.state.set(key, structuredClone(value))
  }
}

test('Cloudflare Worker and client contract on local workerd with SQLite and R2', async (t) => {
  const { code } = await transform(await readFile(new URL('./worker.ts', import.meta.url), 'utf8'), {
    loader: 'ts',
    format: 'esm',
  })
  const mf = new Miniflare(
    convertV4MiniflareOptions({
      modules: true,
      script: code,
      compatibilityDate: '2026-12-01',
      durableObjects: { LIBRARIES: { className: 'Library', useSQLite: true } },
      r2Buckets: ['BLOBS'],
      bindings: {
        LIBRARY_TOKENS: JSON.stringify({
          one: token,
          two: otherToken,
          plain: token,
          settings: token,
          race: token,
        }),
      },
    }),
  )
  t.after(() => mf.dispose())
  let races = 0
  let gate: (() => void) | undefined
  let gatePromise: Promise<void> | undefined
  let publicationCount = 0
  let injectLocalEdit: (() => void) | undefined
  const fetch: typeof globalThis.fetch = async (input, init) => {
    const url = new URL(String(input))
    assert.equal(url.origin, origin)
    assert.equal(init?.redirect, 'error')
    if (url.pathname.endsWith('/head') && init?.method === 'PUT') {
      injectLocalEdit?.()
      injectLocalEdit = undefined
      if (gatePromise) {
        publicationCount++
        if (publicationCount === 2) {
          gate!()
          gatePromise = undefined
        } else await gatePromise
      }
    }
    const response = await mf.dispatchFetch(url, init as Parameters<typeof mf.dispatchFetch>[1])
    if (response.status === 409) races++
    return response as unknown as Response
  }
  t.mock.method(globalThis, 'fetch', fetch)
  const api = (path: string, method = 'GET', body?: string | Uint8Array, key = token) =>
    mf.dispatchFetch(origin + path, { method, headers: { Authorization: `Bearer ${key}` }, body })
  const base = '/v1/libraries/one'
  const bucket = await mf.getR2Bucket('BLOBS')

  await t.test(
    'authentication precedes storage; tokens and objects are scoped to one library',
    async () => {
      for (const path of [base, base + '/objects/' + 'a'.repeat(64), base + '/head'])
        assert.equal((await api(path, 'GET', undefined, 'wrong')).status, 401)
      assert.equal((await api('/v1/libraries/two')).status, 401)
      assert.equal((await api('/v1/libraries/unknown')).status, 401)
      assert.equal((await bucket.list()).objects.length, 0)
      assert.match(await checkConnection(options), /Cloudflare Worker/)
      assert.equal((await bucket.list()).objects.length, 0, 'probe must not write')
      const a = new Cloudflare(origin, 'one', token)
      const b = new Cloudflare(origin, 'two', otherToken)
      await a.verifyConnection()
      await b.verifyConnection()
      assert.notEqual(a.identity, b.identity)
      assert(a.identity.startsWith('cloudflare:'))
      const bytes = Buffer.from('scoped payload')
      const hash = await a.writeBlob(bytes)
      assert.deepEqual(await a.readBlob(hash), bytes)
      await assert.rejects(b.readBlob(hash), /404/)
      assert.equal((await api(base + '/objects/' + hash, 'PUT', new Uint8Array([1]))).status, 400)
      assert.deepEqual(await a.readBlob(hash), bytes, 'invalid overwrite must preserve content')
    },
  )

  await t.test(
    'CAS requires an exact head and existing objects; simultaneous first writers cannot both win',
    async () => {
      const remote = new Cloudflare(origin, 'race', token)
      await remote.verifyConnection()
      const head = (await remote.head(true))!
      const manifest = await remote.writeBlob(Buffer.from('manifest fixture'))
      const raceBase = '/v1/libraries/race/head'
      assert.equal((await api(raceBase, 'PUT', JSON.stringify({ manifest, objects: [] }))).status, 400)
      assert.equal(
        (
          await api(
            raceBase,
            'PUT',
            JSON.stringify({ expected: '0', manifest, objects: ['b'.repeat(64)] }),
          )
        ).status,
        422,
      )
      assert.equal(await remote.head(false), undefined)
      const results = await Promise.all([
        remote.publish(head, manifest, []),
        remote.publish(head, manifest, []),
      ])
      assert.deepEqual(results.sort(), [false, true])
      const saved = await remote.head(false)
      assert.equal(await remote.publish(head, manifest, []), false)
      assert.deepEqual(await remote.head(false), saved)
    },
  )

  await t.test(
    'encrypted two-device sync converges after races, audio edits and delete-vs-edit',
    async () => {
      const a = new Device(),
        b = new Device()
      const original = { id, updatedAt: 1, notes: 'private note', objects: [], tracks: [audioName] }
      await a.put(original)
      await a.writeAudio(id, audioName, Buffer.from('private audio'))
      await synchronize(options, a, noop, 'new')
      await synchronize(options, b, noop, 'existing')
      assert.deepEqual(a.items, b.items)
      assert.deepEqual(a.audio, b.audio)
      for (const object of (await bucket.list({ prefix: 'one/' })).objects) {
        const bytes = Buffer.from(await (await bucket.get(object.key))!.arrayBuffer())
        assert(!bytes.includes('private note'))
        assert(!bytes.includes('private audio'))
        assert(!bytes.includes(id))
      }
      await a.put({ ...original, updatedAt: 2, notes: 'A' })
      await b.put({ ...original, updatedAt: 2, notes: 'B' })
      await a.writeAudio(id, audioName, Buffer.from('new A audio'))
      await b.writeAudio(id, audioName, Buffer.from('new B audio'))
      gatePromise = new Promise((resolve) => {
        gate = resolve
      })
      publicationCount = 0
      const beforeRaces = races
      await Promise.all([synchronize(options, a, noop), synchronize(options, b, noop)])
      assert(races > beforeRaces)
      await synchronize(options, a, noop)
      await synchronize(options, b, noop)
      assert.deepEqual(a.items, b.items)
      assert.deepEqual(a.audio, b.audio)
      // Both replacement audio chunks and the original chunk remain recoverable.
      assert.deepEqual((await a.list()).map((item) => item.notes).sort(), ['A', 'B', 'private note'])
      const main = a.items.get(id)!
      await a.put({ ...main, updatedAt: 3, deleted: true })
      await b.put({ ...main, updatedAt: 4, notes: 'surviving edit' })
      await synchronize(options, a, noop)
      await synchronize(options, b, noop)
      await synchronize(options, a, noop)
      assert.deepEqual(a.items, b.items)
      assert.equal(a.items.get(id)?.deleted, true)
      assert(
        (await a.list()).some((item) => item.notes === 'surviving edit' && item.syncConflictOf === id),
      )
      assert.deepEqual(await synchronize(options, b, noop), { pulled: 0, pushed: 0 })
      const remote = new Cloudflare(origin, 'one', token)
      const before = await remote.head(false)
      await assert.rejects(synchronize({ ...options, passphrase: 'wrong' }, b, noop), /Неверный пароль/)
      await assert.rejects(synchronize(options, new Device(), noop, 'new'), /уже есть архив/)
      assert.deepEqual(await remote.head(false), before)
      assert([...a.state.keys()].every((key) => key.startsWith('cloudflare:')))
    },
  )

  await t.test('plaintext without audio, settings, and local edits during publish', async () => {
    const plain = { ...options, repo: 'plain', encrypted: false, passphrase: '', audio: false }
    const a = new Device(),
      b = new Device()
    await a.put({ id, updatedAt: 1, notes: 'plain note', objects: [{ id: 'task', content: 'hello' }] })
    await a.writeAudio(id, audioName, Buffer.from('not uploaded'))
    await synchronize(plain, a, noop, 'new')
    await synchronize(plain, b, noop, 'existing')
    assert.equal((await b.listAudio(id)).length, 0)
    await a.put({
      id,
      updatedAt: 2,
      notes: 'next',
      objects: [],
      syncDeletedObjects: [{ object: { id: 'task', content: 'hello' }, deletedAt: 2 }],
    })
    injectLocalEdit = () => {
      a.items.set(id, { ...a.items.get(id)!, updatedAt: 3, notes: 'typed during upload' })
    }
    await synchronize(plain, a, noop)
    assert.equal(a.items.get(id)?.notes, 'typed during upload')
    await synchronize(plain, a, noop)
    await synchronize(plain, b, noop)
    assert.deepEqual(a.items, b.items)
    assert.equal(b.items.get(id)?.notes, 'typed during upload')
    assert.deepEqual(b.items.get(id)?.objects, [])
    assert.equal((b.items.get(id)?.syncDeletedObjects as unknown[]).length, 1)
    const c = new Device(),
      d = new Device()
    let cSettings = { theme: 'dark' },
      dSettings = { theme: 'light' }
    c.settings = {
      read: () => cSettings,
      sanitize: (v) => ({ theme: v.theme }),
      apply: (v) => {
        cSettings = v as typeof cSettings
      },
    }
    d.settings = {
      read: () => dSettings,
      sanitize: (v) => ({ theme: v.theme }),
      apply: (v) => {
        dSettings = v as typeof dSettings
      },
    }
    await synchronize({ ...options, repo: 'settings' }, c, noop, 'new')
    await synchronize({ ...options, repo: 'settings' }, d, noop, 'existing')
    assert.deepEqual(dSettings, cSettings)
  })

  await t.test(
    'corruption and missing history fail without advancing the head or local baseline',
    async () => {
      const plain = { ...options, repo: 'plain', encrypted: false, passphrase: '', audio: false }
      const a = new Device()
      await synchronize(plain, a, noop, 'existing')
      const remote = new Cloudflare(origin, 'plain', token)
      const head = (await remote.head(false))!
      const state = structuredClone(a.state)
      const saved = await remote.readBlob(head.manifest!)
      await bucket.put('plain/' + head.manifest, 'corrupted')
      await assert.rejects(synchronize(plain, a, noop), /Хеш/)
      assert.deepEqual(a.state, state)
      await bucket.put('plain/' + head.manifest, saved)
      const empty = await remote.writeBlob(Buffer.from(JSON.stringify({ version: 1, items: [] })))
      assert.equal(await remote.publish(head, empty, []), true)
      await assert.rejects(synchronize(plain, a, noop), /отсутствуют ранее/)
      assert.deepEqual(a.state, state)
      assert.equal((await remote.head(false))?.manifest, empty)
    },
  )
})

test('client refuses unsafe endpoint URLs before sending a token', async () => {
  for (const url of [
    'http://example.test',
    'https://user:pass@example.test',
    'https://example.test/path',
    'https://example.test/?token=secret',
    'https://example.test/#x',
  ])
    assert.throws(() => new Cloudflare(url, 'one', token))
  assert.throws(() => new Cloudflare(origin, '../two', token))
  assert.throws(() => new Cloudflare(origin, 'one', ''))
  assert.equal(blobId(Buffer.from('x')).length, 64)
})
