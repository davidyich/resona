import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readdirSync, unlinkSync, rmSync } from 'node:fs'
import { LibraryStorage, uuid, filename, type Keychain } from './library-storage'
export { KeyStoreUnavailable, PasswordError } from './library-storage'
import { t } from './i18n'
import { join } from 'node:path'
import { stat } from 'node:fs/promises'
import { defaults, sections, validSectionOrder, type Entry, type Settings } from './domain'
import { normalizeProviderPreferences } from './provider-settings'
import { topicValid } from './objects'
import { statusPatch, validTaskStatuses } from './task-status'
import { updateObjectFiles } from './object-markdown'
import type { SyncStore, SyncState } from '../sync'

const maxCachedDigests = 2048
function checkId(id: string) {
  if (!uuid.test(id)) throw Error('Неверный идентификатор записи')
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
    (e.summarySources != null &&
      (!Array.isArray(e.summarySources) ||
        !e.summarySources.every((id) => typeof id === 'string' && uuid.test(id)))) ||
    (e.originalDictation != null && typeof e.originalDictation !== 'string') ||
    (e.analysisSummary != null && typeof e.analysisSummary !== 'string')
  )
    throw Error('Неверный формат записи')
}
const blank = (): Settings => ({
  ...defaults,
  keys: { openai: '', polza: '', deepseek: '', openrouter: '', token: '', passphrase: '' },
})
export class Vault {
  #index = new Map<string, Entry>()
  #availability = new Map<string, boolean>()
  #digests = new Map<string, { mtime: number; size: number; digest: string }>()
  prefs: Settings
  markdownError = false
  #loading = true
  #revision = 0
  get revision() {
    return this.#revision
  }
  static isNew(root: string) {
    return !existsSync(root) || readdirSync(root).length === 0
  }
  static protection = LibraryStorage.protection
  static async open(root: string, safe: Keychain, password?: string) {
    return new Vault(root, await LibraryStorage.open(root, safe, password))
  }
  get libraryProtection() {
    return this.storage.protection
  }
  recoveryPassword() {
    return this.storage.recoveryPassword()
  }
  async setEncryption(enabled: boolean) {
    if (enabled && (this.prefs.markdownObjects || this.markdownError))
      throw Error(
        t(
          'Сначала отключите копии в Markdown и сохраните настройки.',
          'Turn off Markdown copies and save settings first.',
        ),
      )
    await this.storage.setEncryption(enabled)
    this.#digests.clear()
  }
  private constructor(
    readonly root: string,
    private storage: LibraryStorage,
  ) {
    const ids = storage.records()
    const { dense, style, ...saved } = this.json('settings') ?? {}
    const ordered = Array.isArray(saved.sectionOrder) ? saved.sectionOrder : []
    const order = [
      ...new Set([...ordered.filter((id: string) => sections.some((s) => s === id)), ...sections]),
    ]
    this.prefs = {
      ...blank(),
      ...saved,
      taskStatuses: validTaskStatuses(saved.taskStatuses) ? saved.taskStatuses : [],
      sectionOrder: validSectionOrder(order) ? order : [...sections],
    }
    this.prefs = { ...this.prefs, ...normalizeProviderPreferences(this.prefs) }
    for (const id of ids) {
      const record = JSON.parse(storage.read(id).toString()) as Entry
      validate(record)
      if (record.id !== id) throw Error('Неверный идентификатор записи')
      this.#index.set(record.id, record)
      if (!record.deleted && ['processing', 'recording', 'importing'].includes(record.status))
        this.update(record.id, {
          status: 'pending',
          message: 'Работа была прервана. Сохранены доступные фрагменты.',
        })
    }
    this.#loading = false
    if (this.prefs.markdownObjects) this.refreshMarkdown()
  }
  get objectsFolder() {
    return join(this.root, 'Objects')
  }
  private refreshMarkdown() {
    try {
      updateObjectFiles(this.objectsFolder, this.prefs.markdownObjects ? this.all() : [])
      this.markdownError = false
    } catch {
      // A broken external copy must not turn a successful vault write into a failed save.
      this.markdownError = true
    }
  }
  private json(name: string) {
    return existsSync(this.storage.path(name))
      ? JSON.parse(this.storage.read(name).toString())
      : undefined
  }
  lastDigest(period: 'daily' | 'weekly') {
    return this.json('digest-' + period)?.key as string | undefined
  }
  completeDigest(period: 'daily' | 'weekly', key: string) {
    this.storage.write('digest-' + period, Buffer.from(JSON.stringify({ key })))
  }
  settings(next: Settings) {
    if (this.libraryProtection !== 'plain' && next.markdownObjects && !this.prefs.markdownObjects)
      throw Error(
        t(
          'Копии в Markdown доступны без шифрования.',
          'Markdown copies require an unencrypted library.',
        ),
      )
    const previous = this.prefs
    const removed = new Set(
      previous.taskStatuses
        .filter((status) => !next.taskStatuses.some((s) => s.id === status.id))
        .map((status) => status.id),
    )
    this.storage.write('settings', Buffer.from(JSON.stringify(next)))
    this.prefs = next
    if (removed.size) {
      // Update each recording once, even when several of its tasks shared a deleted column.
      for (const e of this.all()) {
        const affected = (o: Entry['objects'][number]) =>
          o.type === 'task' && !!o.status && removed.has(o.status)
        if (e.objects.some(affected))
          this.update(e.id, {
            objects: e.objects.map((o) => (affected(o) ? { ...o, ...statusPatch('active') } : o)),
          })
      }
    }
    if (previous.markdownObjects !== next.markdownObjects || this.markdownError) this.refreshMarkdown()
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
    const old = this.#index.get(e.id)
    this.storage.write(e.id, Buffer.from(JSON.stringify(e)))
    this.#index.set(e.id, e)
    this.#revision++
    this.#availability.delete(e.id)
    if (e.deleted) rmSync(join(this.root, e.id), { recursive: true, force: true })
    if (
      !this.#loading &&
      this.prefs.markdownObjects &&
      (old?.objects?.length || e.objects?.length) &&
      old?.objects !== e.objects
    )
      this.refreshMarkdown()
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
    this.storage.assertWritable()
    if (this.get(id).status !== 'importing') throw Error('Import already committed')
    rmSync(join(this.root, id), { recursive: true, force: true })
    unlinkSync(this.storage.path(id))
    this.#index.delete(id)
    this.#revision++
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
      this.storage.write(id + '/' + name, data)
      this.#revision++
      return data
    }
    return this.storage.read(id + '/' + name)
  }
  available(id: string) {
    const cached = this.#availability.get(id)
    if (cached !== undefined) return cached
    const e = this.get(id)
    const ready =
      e.tracks.length > 0 && e.tracks.every((t) => existsSync(this.storage.path(id + '/' + t.name)))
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
              .filter((n) => n.endsWith(this.storage.encrypted ? '.flac.box' : '.flac'))
              .map((n) => n.replace(/\.box$/, ''))
              .filter((n) => filename.test(n))
              .sort()
          : []
      },
      // Avoid reading and decrypting the whole archive every two minutes.
      audioDigest: async (id, name) => {
        checkId(id)
        if (!filename.test(name)) throw Error('Неверное имя аудиофайла')
        const key = id + '/' + name
        const info = await stat(this.storage.path(key))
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
        this.storage.write(stateKey(repo), Buffer.from(JSON.stringify(state)))
      },
    }
  }
}
