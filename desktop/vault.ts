import { createCipheriv, createDecipheriv, randomBytes, randomUUID, createHash } from 'node:crypto'
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  writeFileSync,
  renameSync,
  unlinkSync,
  rmSync,
} from 'node:fs'
import { join } from 'node:path'
import { stat } from 'node:fs/promises'
import { defaults, sections, validSectionOrder, type Entry, type Settings } from './domain'
import { normalizeProviderPreferences } from './provider-settings'
import { topicValid } from './objects'
import type { SyncStore, SyncState } from '../sync'

interface Keychain {
  isAsyncEncryptionAvailable(): Promise<boolean>
  encryptStringAsync(s: string): Promise<Buffer>
  decryptStringAsync(b: Buffer): Promise<{ result: string; shouldReEncrypt: boolean }>
}
export class KeyStoreUnavailable extends Error {
  constructor() {
    super('Системное хранилище ключей недоступно')
  }
}

// Only failures from the OS key store are retryable here. Keep file and vault errors separate.
async function withKeyStore<T>(request: () => Promise<T>): Promise<T> {
  try {
    return await request()
  } catch {
    throw new KeyStoreUnavailable()
  }
}
const uuid = /^[a-f\d]{8}-(?:[a-f\d]{4}-){3}[a-f\d]{12}$/i
const filename = /^(mic|system)-\d{6}\.flac$/
const maxCachedDigests = 2048
function checkId(id: string) {
  if (!uuid.test(id)) throw Error('Неверный идентификатор записи')
}
function atomic(path: string, data: Buffer) {
  const tmp = path + '.' + randomUUID() + '.tmp'
  try {
    writeFileSync(tmp, data, { mode: 0o600, flag: 'wx', flush: true })
    renameSync(tmp, path)
  } finally {
    if (existsSync(tmp)) unlinkSync(tmp)
  }
}
function validate(e: Entry) {
  checkId(e.id)
  if (!Number.isSafeInteger(e.updatedAt)) throw Error('Повреждена дата изменения')
  if (e.deleted === true) return
  if (
    !['meeting', 'note', 'dictation'].includes(e.kind) ||
    typeof e.notes !== 'string' ||
    typeof e.title !== 'string' ||
    (e.titleSource !== undefined && !['default', 'manual', 'ai'].includes(e.titleSource)) ||
    !Number.isFinite(e.duration) ||
    e.duration < 0 ||
    !Number.isFinite(e.createdAt) ||
    (e.source != null && typeof e.source !== 'string') ||
    (e.message != null && typeof e.message !== 'string') ||
    !Array.isArray(e.tracks) ||
    !e.tracks.every(
      (t) =>
        filename.test(t.name) &&
        t.name.startsWith(t.channel + '-') &&
        Number.isSafeInteger(t.samples) &&
        t.samples > 0 &&
        t.samples <= 16000 * 30 &&
        Number.isFinite(t.start) &&
        t.start >= 0,
    ) ||
    !Array.isArray(e.segments) ||
    !e.segments.every(
      (s) =>
        ['system', 'mic'].includes(s.channel) &&
        typeof s.text === 'string' &&
        Number.isFinite(s.start) &&
        Number.isFinite(s.end),
    ) ||
    !Array.isArray(e.objects) ||
    !e.objects.every(topicValid) ||
    (e.suggestions !== undefined &&
      (!Array.isArray(e.suggestions) || !e.suggestions.every(topicValid))) ||
    (e.objectRecord != null &&
      (e.objectRecord !== true ||
        e.kind !== 'note' ||
        e.objects.length !== 1 ||
        !e.objects[0].title.trim() ||
        e.tracks.length !== 0 ||
        e.segments.length !== 0)) ||
    (e.analysisSummary != null && typeof e.analysisSummary !== 'string')
  )
    throw Error('Неверный формат записи')
}
const blank = (): Settings => ({
  ...defaults,
  keys: { openai: '', polza: '', deepseek: '', openrouter: '', token: '', passphrase: '' },
})
export class Vault {
  #key: Buffer
  #index = new Map<string, Entry>()
  #availability = new Map<string, boolean>()
  #digests = new Map<string, { mtime: number; size: number; digest: string }>()
  prefs: Settings
  static isNew(root: string) {
    return !existsSync(root) || readdirSync(root).length === 0
  }
  static async open(root: string, safe: Keychain) {
    mkdirSync(root, { recursive: true, mode: 0o700 })
    const path = join(root, 'master.key')
    if (!(await withKeyStore(() => safe.isAsyncEncryptionAvailable()))) throw new KeyStoreUnavailable()
    if (!existsSync(path)) {
      if (readdirSync(root).some((n) => n.endsWith('.box')))
        throw Error('Не найден ключ существующего архива')
      const master = randomBytes(32)
      atomic(path, await withKeyStore(() => safe.encryptStringAsync(master.toString('base64'))))
      return new Vault(root, master)
    }
    const wrapped = readFileSync(path)
    const { result, shouldReEncrypt } = await withKeyStore(() => safe.decryptStringAsync(wrapped))
    const key = Buffer.from(result, 'base64')
    if (key.length !== 32) throw Error('Не удалось открыть ключ архива')
    const vault = new Vault(root, key)
    if (shouldReEncrypt) atomic(path, await withKeyStore(() => safe.encryptStringAsync(result)))
    return vault
  }
  private constructor(
    readonly root: string,
    key: Buffer,
  ) {
    this.#key = key
    const { dense, style, ...saved } = this.json('settings') ?? {}
    const ordered = Array.isArray(saved.sectionOrder) ? saved.sectionOrder : []
    const order = [
      ...new Set([...ordered.filter((id: string) => sections.some((s) => s === id)), ...sections]),
    ]
    this.prefs = {
      ...blank(),
      ...saved,
      sectionOrder: validSectionOrder(order) ? order : [...sections],
    }
    this.prefs = { ...this.prefs, ...normalizeProviderPreferences(this.prefs) }
    for (const file of readdirSync(root)) {
      if (!file.endsWith('.box') || !uuid.test(file.slice(0, -4))) continue
      const record = this.json(file.slice(0, -4)) as Entry
      validate(record)
      this.#index.set(record.id, record)
      if (!record.deleted && ['processing', 'recording', 'importing'].includes(record.status))
        this.update(record.id, {
          status: 'pending',
          message: 'Работа была прервана. Сохранены доступные фрагменты.',
        })
    }
  }
  private read(name: string) {
    const data = readFileSync(join(this.root, name + '.box'))
    const dec = createDecipheriv('aes-256-gcm', this.#key, data.subarray(0, 12))
    dec.setAAD(Buffer.from('resona/1/' + name))
    dec.setAuthTag(data.subarray(12, 28))
    return Buffer.concat([dec.update(data.subarray(28)), dec.final()])
  }
  private write(name: string, raw: Buffer) {
    const nonce = randomBytes(12),
      enc = createCipheriv('aes-256-gcm', this.#key, nonce)
    enc.setAAD(Buffer.from('resona/1/' + name))
    const data = Buffer.concat([enc.update(raw), enc.final()])
    atomic(join(this.root, name + '.box'), Buffer.concat([nonce, enc.getAuthTag(), data]))
  }
  private json(name: string) {
    return existsSync(join(this.root, name + '.box'))
      ? JSON.parse(this.read(name).toString())
      : undefined
  }
  lastDigest(period: 'daily' | 'weekly') {
    return this.json('digest-' + period)?.key as string | undefined
  }
  completeDigest(period: 'daily' | 'weekly', key: string) {
    this.write('digest-' + period, Buffer.from(JSON.stringify({ key })))
  }
  settings(next: Settings) {
    this.write('settings', Buffer.from(JSON.stringify(next)))
    this.prefs = next
  }
  get(id: string) {
    const e = this.#index.get(id)
    if (!e || e.deleted) throw Error('Запись удалена')
    return e
  }
  all() {
    return Array.from(this.#index.values())
      .filter((e) => !e.deleted)
      .sort((a, b) => b.createdAt - a.createdAt)
  }
  put(e: Entry) {
    validate(e)
    this.write(e.id, Buffer.from(JSON.stringify(e)))
    this.#index.set(e.id, e)
    this.#availability.delete(e.id)
    if (e.deleted) rmSync(join(this.root, e.id), { recursive: true, force: true })
    return e
  }
  update(id: string, patch: Partial<Entry>) {
    const old = this.get(id)
    const updatedAt = Math.max(Date.now(), old.updatedAt + 1)
    const removed = Array.isArray(patch.objects)
      ? old.objects.filter((object) => !patch.objects!.some((next) => next.id === object.id))
      : []
    return this.put({
      ...old,
      ...patch,
      id,
      updatedAt,
      ...(removed.length
        ? {
            syncDeletedObjects: [
              ...(Array.isArray(old.syncDeletedObjects) ? old.syncDeletedObjects : []),
              ...removed.map((object) => ({ object, deletedAt: updatedAt })),
            ],
          }
        : {}),
    })
  }
  // A partial import has never been published. Don't sync a deletion for it.
  discardImport(id: string) {
    checkId(id)
    if (this.get(id).status !== 'importing') throw Error('Import already committed')
    rmSync(join(this.root, id), { recursive: true, force: true })
    unlinkSync(join(this.root, id + '.box'))
    this.#index.delete(id)
    this.#availability.delete(id)
  }
  remove(id: string) {
    const old = this.get(id)
    const updatedAt = Math.max(Date.now(), old.updatedAt + 1)
    const snapshots = [
      ...(Array.isArray(old.syncDeletedObjects) ? old.syncDeletedObjects : []),
      ...(old.objectRecord ? old.objects.map((object) => ({ object, deletedAt: updatedAt })) : []),
    ]
    this.put({
      id,
      deleted: true,
      updatedAt,
      ...(old.objectRecord ? { objectRecord: true } : {}),
      ...(old.syncConflictOf ? { syncConflictOf: old.syncConflictOf } : {}),
      ...(snapshots.length ? { syncDeletedObjects: snapshots } : {}),
    } as Entry)
  }
  audio(id: string, name: string, data?: Buffer) {
    checkId(id)
    if (!filename.test(name)) throw Error('Неверное имя аудиофайла')
    if (data) {
      this.#digests.delete(id + '/' + name)
      this.#availability.delete(id)
      mkdirSync(join(this.root, id), { recursive: true, mode: 0o700 })
      this.write(id + '/' + name, data)
      return data
    }
    return this.read(id + '/' + name)
  }
  available(id: string) {
    const cached = this.#availability.get(id)
    if (cached !== undefined) return cached
    const e = this.get(id)
    const ready =
      e.tracks.length > 0 && e.tracks.every((t) => existsSync(join(this.root, id, t.name + '.box')))
    this.#availability.set(id, ready)
    return ready
  }
  store(): SyncStore {
    const stateKey = (repo: string) =>
      'sync-' + createHash('sha256').update(repo.toLowerCase()).digest('hex')
    return {
      list: async () => Array.from(this.#index.values()),
      put: async (item, expected) => {
        const local = this.#index.get(item.id)
        if (expected !== undefined && (local?.updatedAt ?? null) !== (expected?.updatedAt ?? null))
          throw Error('Запись изменилась во время синхронизации. Повторите попытку.')
        this.put(item as Entry)
      },
      listAudio: async (id) => {
        checkId(id)
        const dir = join(this.root, id)
        return existsSync(dir)
          ? readdirSync(dir)
              .filter((n) => n.endsWith('.flac.box'))
              .map((n) => n.slice(0, -4))
              .sort()
          : []
      },
      // Avoid reading and decrypting the whole archive every two minutes.
      audioDigest: async (id, name) => {
        checkId(id)
        if (!filename.test(name)) throw Error('Неверное имя аудиофайла')
        const key = id + '/' + name
        const info = await stat(join(this.root, key + '.box'))
        const cached = this.#digests.get(key)
        if (cached && cached.mtime === info.mtimeMs && cached.size === info.size) return cached.digest
        if (info.size > 6 * 1024 * 1024 + 28) throw Error('Слишком большой фрагмент аудио')
        const digest = createHash('sha256').update(this.audio(id, name)).digest('hex')
        this.#digests.delete(key)
        this.#digests.set(key, { mtime: info.mtimeMs, size: info.size, digest })
        if (this.#digests.size > maxCachedDigests) {
          const oldest = this.#digests.keys().next()
          if (!oldest.done) this.#digests.delete(oldest.value)
        }
        return digest
      },
      readAudio: async (id, name) => this.audio(id, name),
      writeAudio: async (id, name, data) => {
        this.audio(id, name, data)
      },
      readState: async (repo) => this.json(stateKey(repo)) as SyncState | undefined,
      writeState: async (repo, state) => {
        this.write(stateKey(repo), Buffer.from(JSON.stringify(state)))
      },
    }
  }
}
