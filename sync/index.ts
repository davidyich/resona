import { repositoryName, validRepository } from './repository.ts'
import { createHash } from 'node:crypto'
import { Envelope } from './crypto.ts'
import { GitHub, GitHubError, isSha } from './github.ts'
import { Cloudflare } from './cloudflare.ts'
import type { SyncProvider } from './cloudflare-config.ts'
import type { SyncTransport } from './transport.ts'

export interface SyncOptions {
  syncProvider?: SyncProvider
  syncEndpoint?: string
  repo: string
  token: string
  encrypted: boolean
  passphrase: string
  audio: boolean
}

export interface SyncItem {
  id: string
  updatedAt: number
  deleted?: boolean
  [key: string]: unknown
}

export interface ArchivedObject {
  entryId: string
  object: Record<string, unknown> & { id: string }
  deletedAt: number
}

export type SyncSettings = Record<string, unknown>

export interface SyncState {
  settings?: Record<string, string>
  revisions: Record<string, string>
}

export interface SyncStore {
  settings?: {
    read(): SyncSettings
    sanitize(input: SyncSettings): SyncSettings
    apply(values: SyncSettings, expected: SyncSettings): void
  }
  list(): Promise<SyncItem[]>
  put(item: SyncItem, expected?: SyncItem | null): Promise<void>
  listAudio(id: string): Promise<string[]>
  readAudio(id: string, name: string): Promise<Buffer>
  audioDigest?(id: string, name: string): Promise<string>
  writeAudio(id: string, name: string, data: Buffer): Promise<void>
  readState(repo: string): Promise<SyncState | undefined>
  writeState(repo: string, state: SyncState): Promise<void>
}

interface Audio {
  hash: string
  sha?: string
  source?: string
}

interface Version {
  item: SyncItem
  revision: string
  audio: Map<string, Audio>
  localAudioSource?: string
}

const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i
const audioName = /^(mic|system)-[0-9]{6}\.flac$/
const digest = /^[0-9a-f]{64}$/
const audioLimit = 6 * 1024 * 1024
const hash = (bytes: string | Buffer) => createHash('sha256').update(bytes).digest('hex')

function canonical(value: unknown): string {
  return JSON.stringify(value, (_key, child: unknown) =>
    child && typeof child === 'object' && !Array.isArray(child)
      ? Object.fromEntries(Object.entries(child).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
      : child,
  )
}

function version(item: SyncItem, audio = new Map<string, Audio>()): Version {
  if (
    !item ||
    typeof item.id !== 'string' ||
    !uuid.test(item.id) ||
    !Number.isSafeInteger(item.updatedAt) ||
    (item.deleted !== undefined && typeof item.deleted !== 'boolean')
  ) {
    throw new Error('Некорректная запись библиотеки Resona')
  }
  return { item, revision: hash(canonical(item)), audio }
}

function readManifest(bytes: Buffer): {
  items: Map<string, Version>
  objectArchive: ArchivedObject[]
  settings?: SyncSettings
} {
  let manifest: {
    version: number
    items: [SyncItem, [string, string, string][]][]
    settings?: SyncSettings
    objectArchive?: ArchivedObject[]
  }
  try {
    manifest = JSON.parse(bytes.toString('utf8'))
  } catch {
    throw new Error('Некорректный манифест Resona')
  }
  if (manifest?.version !== 1 || !Array.isArray(manifest.items))
    throw new Error('Неподдерживаемый манифест Resona')
  const items = new Map<string, Version>()
  for (const record of manifest.items) {
    if (!Array.isArray(record) || record.length !== 2) throw new Error('Некорректный манифест Resona')
    const [item, files] = record
    const entry = version(item)
    if (items.has(item.id) || !Array.isArray(files)) throw new Error('Некорректный манифест Resona')
    for (const file of files) {
      if (!Array.isArray(file) || file.length !== 3)
        throw new Error('Некорректная ссылка на аудио в манифесте Resona')
      const [name, hash, sha] = file
      if (
        typeof name !== 'string' ||
        !audioName.test(name) ||
        typeof hash !== 'string' ||
        !digest.test(hash) ||
        !isSha(sha) ||
        entry.audio.has(name)
      ) {
        throw new Error('Некорректная ссылка на аудио в манифесте Resona')
      }
      entry.audio.set(name, { hash, sha })
    }
    items.set(item.id, entry)
  }
  const objectArchive = manifest.objectArchive ?? []
  if (!Array.isArray(objectArchive) || objectArchive.some((entry) => !validArchivedObject(entry)))
    throw new Error('Некорректный архив объектов Resona')
  if (
    manifest.settings !== undefined &&
    (!manifest.settings || typeof manifest.settings !== 'object' || Array.isArray(manifest.settings))
  )
    throw new Error('Некорректные настройки Resona')
  return { items, objectArchive, settings: manifest.settings }
}

function validArchivedObject(entry: ArchivedObject): boolean {
  return (
    !!entry &&
    typeof entry.entryId === 'string' &&
    uuid.test(entry.entryId) &&
    Number.isSafeInteger(entry.deletedAt) &&
    !!entry.object &&
    typeof entry.object === 'object' &&
    !Array.isArray(entry.object) &&
    typeof entry.object.id === 'string' &&
    entry.object.id.length > 0
  )
}

// Archive only explicitly removed objects. A missing recording or an unknown initial
// object list never counts as a deletion. Snapshot identity keeps concurrent variants.
function archiveObjects(
  local: Map<string, Version>,
  remote: Map<string, Version>,
  saved: ArchivedObject[],
) {
  const archived = new Map<string, ArchivedObject>()
  const sourceId = (item: SyncItem) =>
    typeof item.syncConflictOf === 'string' && uuid.test(item.syncConflictOf)
      ? item.syncConflictOf
      : item.id
  const add = (entry: ArchivedObject) => {
    if (!validArchivedObject(entry)) throw new Error('Некорректный архив объектов Resona')
    const key = canonical([entry.entryId, entry.object])
    const before = archived.get(key)
    if (!before || entry.deletedAt > before.deletedAt) archived.set(key, entry)
  }
  saved.forEach(add)
  for (const { item } of [...local.values(), ...remote.values()]) {
    if (item.syncDeletedObjects === undefined) continue
    if (!Array.isArray(item.syncDeletedObjects)) throw new Error('Некорректный архив объектов Resona')
    for (const value of item.syncDeletedObjects) {
      add({ ...value, entryId: sourceId(item) } as ArchivedObject)
    }
  }
  const removed = new Map<string, number>()
  for (const entry of archived.values()) {
    const key = canonical([entry.entryId, entry.object.id])
    removed.set(key, Math.max(entry.deletedAt, removed.get(key) ?? 0))
  }
  for (const { item } of [...local.values(), ...remote.values()]) {
    if (!Array.isArray(item.objects)) continue
    for (const object of item.objects) {
      const deletedAt = removed.get(canonical([sourceId(item), object?.id]))
      if (deletedAt !== undefined) add({ entryId: sourceId(item), object, deletedAt })
    }
  }
  const objectArchive = [...archived.entries()]
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([, entry]) => entry)
  const byEntry = new Map<string, ArchivedObject[]>()
  for (const entry of objectArchive) {
    const group = byEntry.get(entry.entryId) ?? []
    group.push(entry)
    byEntry.set(entry.entryId, group)
  }
  return { objectArchive, byEntry, removed, sourceId }
}

function suppressRemovedObjects(
  merged: Map<string, Version>,
  archive: ReturnType<typeof archiveObjects>,
) {
  for (const [id, entry] of merged) {
    const { item } = entry
    const entryId = archive.sourceId(item)
    const snapshots = archive.byEntry.get(entryId)
    if (!snapshots?.length) continue
    const objects = Array.isArray(item.objects)
      ? item.objects.filter((object) => !archive.removed.has(canonical([entryId, object?.id])))
      : item.objects
    // Keep tombstones in records as well, so an older v1 writer dropping the optional
    // archive index cannot make a removed object return on a current client.
    const syncDeletedObjects = snapshots.map(({ object, deletedAt }) => ({ object, deletedAt }))
    const deleted = item.objectRecord === true && Array.isArray(objects) && objects.length === 0
    const next = version(
      {
        ...item,
        ...(objects !== undefined ? { objects } : {}),
        syncDeletedObjects,
        ...(deleted ? { deleted: true } : {}),
      },
      entry.audio,
    )
    merged.set(id, { ...entry, ...next })
  }
}

async function readLocal(store: SyncStore, includeAudio: boolean): Promise<Map<string, Version>> {
  const items = new Map<string, Version>()
  for (const value of await store.list()) {
    const entry = version(JSON.parse(canonical(value)) as SyncItem)
    const { id } = entry.item
    if (items.has(id)) throw new Error('Повторяющийся идентификатор записи Resona')
    if (includeAudio && !entry.item.deleted) {
      for (const name of await store.listAudio(id)) {
        if (!audioName.test(name) || entry.audio.has(name))
          throw new Error('Некорректное имя аудиофайла Resona')
        if (store.audioDigest) {
          const checksum = await store.audioDigest(id, name)
          if (!digest.test(checksum)) throw Error('Некорректная контрольная сумма аудио')
          entry.audio.set(name, { hash: checksum, source: id })
          continue
        }
        const bytes = await store.readAudio(id, name)
        if (bytes.length > audioLimit) throw new Error('Аудиофайл Resona превышает 6 MiB')
        entry.audio.set(name, { hash: hash(bytes), source: id })
      }
    }
    items.set(id, entry)
  }
  return items
}

function audioIdentity(audio: Map<string, Audio>): string {
  return canonical([...audio].map(([name, file]) => [name, file.hash]).sort())
}

function conflictId(id: string, revision: string, audio: string, attempt: number): string {
  const hex = hash(canonical(['Resona conflict v1', id, revision, audio, attempt])).slice(0, 32)
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-8${hex.slice(13, 16)}-8${hex.slice(17, 20)}-${hex.slice(20)}`
}

function merge(
  local: Map<string, Version>,
  remote: Map<string, Version>,
  base: SyncState,
): Map<string, Version> {
  const result = new Map(remote)
  for (const [id, left] of local) {
    const right = remote.get(id)
    if (!right) {
      result.set(id, left)
      continue
    }
    const audio = new Map(right.audio)
    let collision = false
    for (const [name, file] of left.audio) {
      const current = audio.get(name)
      if (!current) audio.set(name, file)
      else if (current.hash !== file.hash) collision = true
    }

    const prior = base.revisions[id]
    const leftChanged = left.revision !== prior
    const rightChanged = right.revision !== prior
    const conflict = left.revision !== right.revision && leftChanged && rightChanged
    if (!conflict && !collision) {
      const item = leftChanged && !rightChanged ? left : right
      result.set(id, { ...item, audio })
      continue
    }

    const leftFirst =
      Boolean(left.item.deleted) !== Boolean(right.item.deleted)
        ? Boolean(left.item.deleted)
        : left.revision === right.revision
          ? audioIdentity(left.audio) < audioIdentity(right.audio)
          : left.revision < right.revision
    const winner = leftFirst ? left : right
    const other = leftFirst ? right : left
    result.set(id, {
      ...winner,
      audio: new Map([
        ...audio,
        ...[...winner.audio].filter(([name, file]) => audio.get(name)?.hash !== file.hash),
      ]),
    })

    if (other.item.deleted) continue
    const otherAudio = collision ? other.audio : audio
    const identity = audioIdentity(otherAudio)
    for (let attempt = 0; ; attempt++) {
      const copyId = conflictId(id, other.revision, identity, attempt)
      const copy = version({ ...other.item, id: copyId, syncConflictOf: id }, otherAudio)
      if (other === left) copy.localAudioSource = id
      const candidates = [local.get(copyId), result.get(copyId)].filter((entry) => entry !== undefined)
      if (candidates.some((entry) => entry.revision !== copy.revision)) continue
      const existing = result.get(copyId)
      if (!existing) result.set(copyId, copy)
      else if (copy.localAudioSource)
        result.set(copyId, { ...existing, localAudioSource: copy.localAudioSource })
      break
    }
  }
  return result
}

function changed(current: Version | undefined, target: Version): boolean {
  return (
    current?.revision !== target.revision ||
    audioIdentity(current.audio) !== audioIdentity(target.audio)
  )
}

async function apply(
  store: SyncStore,
  transport: SyncTransport,
  envelope: Envelope,
  local: Map<string, Version>,
  merged: Map<string, Version>,
  includeAudio: boolean,
  didReadAudio: () => void,
  didReadItem?: () => void,
): Promise<number> {
  let pulled = 0
  // Save conflict copies before replacing the original item or any of its chunks.
  const entries = [...merged.values()].sort(
    (a, b) => Number(!a.item.syncConflictOf) - Number(!b.item.syncConflictOf),
  )
  for (const entry of entries) {
    const { item } = entry
    const before = local.get(item.id)
    let synced = false
    if (includeAudio && !item.deleted) {
      for (const [name, file] of entry.audio) {
        if (before?.audio.get(name)?.hash === file.hash) continue
        const bytes = envelope.unpack(await transport.readBlob(file.sha!), 'audio')
        if (bytes.length > audioLimit || hash(bytes) !== file.hash)
          throw new Error('Нарушена целостность аудио Resona')
        await store.writeAudio(item.id, name, bytes)
        didReadAudio()
        synced = true
      }
    }
    if (!includeAudio && entry.localAudioSource && !item.deleted) {
      const existing = new Set(await store.listAudio(item.id))
      for (const name of await store.listAudio(entry.localAudioSource)) {
        if (!audioName.test(name)) throw new Error('Некорректное имя аудиофайла Resona')
        if (existing.has(name)) continue
        const bytes = await store.readAudio(entry.localAudioSource, name)
        if (bytes.length > audioLimit) throw new Error('Аудиофайл Resona превышает 6 MiB')
        await store.writeAudio(item.id, name, bytes)
        synced = true
      }
    }
    if (before?.revision !== entry.revision) {
      await store.put(item, before?.item ?? null)
      synced = true
    }
    if (synced) pulled++
    didReadItem?.()
  }
  return pulled
}

function connection(options: SyncOptions): SyncTransport {
  if (options.syncProvider === 'cloudflare')
    return new Cloudflare(options.syncEndpoint ?? '', options.repo.trim(), options.token.trim())
  if (options.syncProvider && options.syncProvider !== 'github')
    throw new Error('Unsupported sync provider')
  const repo = repositoryName(options.repo).toLowerCase()
  if (!validRepository(repo)) {
    throw new Error('Укажите репозиторий в формате owner/name')
  }
  if (!options.token.trim()) throw new Error('Укажите токен GitHub')
  return new GitHub(repo, options.token.trim())
}

export async function checkConnection(options: SyncOptions): Promise<string> {
  const transport = connection(options)
  const cloud = options.syncProvider === 'cloudflare'
  try {
    await transport.verifyConnection()
    const head = await transport.head(false)
    const permissions =
      (cloud ? 'Токен предоставляет чтение и запись этой библиотеки.' : transport.writeLimit) ??
      'Для синхронизации токену нужно право Contents: Read and write. Проверка подтвердила чтение.'
    const available = cloud ? 'Cloudflare Worker доступен.' : 'Приватный репозиторий доступен.'
    if (!head?.manifest) {
      const status = cloud || head ? 'Архив Resona ещё не создан.' : 'Репозиторий пока пуст.'
      if (options.encrypted && !options.passphrase.trim()) {
        throw new Error(`${available} ${status} Введите пароль Resona перед первой синхронизацией.`)
      }
      const mode = options.encrypted
        ? 'Пароль Resona можно проверить после первой синхронизации.'
        : 'Выбран открытый режим.'
      return `${available} ${status} ${mode} ${permissions}`
    }
    const bytes = await transport.readBlob(head.manifest)
    if (Envelope.isEncrypted(bytes) !== options.encrypted) {
      throw new Error(
        Envelope.isEncrypted(bytes)
          ? 'Архив Resona зашифрован. Включите шифрование и введите пароль Resona.'
          : 'Архив Resona хранится в открытом виде. Для подключения выберите открытый режим.',
      )
    }
    const envelope = await Envelope.open(options.encrypted, options.passphrase, bytes)
    readManifest(envelope.unpack(bytes, 'manifest'))
    const status = options.encrypted ? 'Пароль Resona подошёл.' : 'Архив читается в открытом режиме.'
    return `${available} ${status} ${permissions}`
  } catch (error) {
    if (error instanceof GitHubError) {
      if (error.status === 401) throw new Error('GitHub отклонил токен. Проверьте, действует ли он.')
      if (error.status === 403 || error.status === 404) {
        throw new Error(
          'GitHub не дал прочитать репозиторий. Проверьте owner/name, доступ токена к репозиторию и право Contents: Read and write.',
        )
      }
      if (error.status === 429)
        throw new Error('GitHub ограничил частоту запросов. Повторите проверку позже.')
    }
    throw error
  }
}

export async function readArchive(
  bytes: Buffer,
  passphrase: string,
  sanitize?: (input: SyncSettings) => SyncSettings,
) {
  const envelope = await Envelope.open(Envelope.isEncrypted(bytes), passphrase, bytes)
  const { items: versions, objectArchive, settings } = readManifest(envelope.unpack(bytes, 'manifest'))
  return {
    items: [...versions.values()].map(({ item }) => item),
    archivedObjects: objectArchive,
    ...(settings !== undefined && sanitize ? { settings: sanitize(settings) } : {}),
    async readAudio(id: string, name: string, readBlob: (sha: string) => Promise<Buffer>) {
      const file = versions.get(id)?.audio.get(name)
      if (!file?.sha) throw new Error('Аудиофайл отсутствует в архиве Resona')
      const audio = envelope.unpack(await readBlob(file.sha), 'audio')
      if (audio.length > audioLimit || hash(audio) !== file.hash)
        throw new Error('Нарушена целостность аудио Resona')
      return audio
    },
  }
}

function fileProgress(message: string, progress: (message: string) => void) {
  let last = Date.now()
  let count = 0
  return () => {
    count++
    if (Date.now() - last >= 1500) {
      progress(`${message} · файлов: ${count}`)
      last = Date.now()
    }
  }
}

export type SyncSetupMode = 'existing' | 'new'

async function protectOrphanAudio(
  store: SyncStore,
  local: Map<string, Version>,
  remote: Map<string, Version>,
) {
  // Partial downloads can leave audio before their metadata was saved. Never
  // overwrite unclaimed chunks whose origin cannot be determined safely.
  for (const [id, entry] of remote) {
    if (local.has(id) || entry.item.deleted) continue
    for (const name of await store.listAudio(id)) {
      if (!audioName.test(name)) throw new Error('Некорректное имя аудиофайла Resona')
      const checksum = store.audioDigest
        ? await store.audioDigest(id, name)
        : hash(await store.readAudio(id, name))
      if (entry.audio.get(name)?.hash !== checksum)
        throw new Error(
          'Локальное аудио отличается от архива Resona. Сохраните локальную библиотеку перед повторным подключением.',
        )
    }
  }
}

export async function synchronize(
  options: SyncOptions,
  store: SyncStore,
  progress: (message: string) => void,
  mode?: SyncSetupMode,
): Promise<{ pulled: number; pushed: number }> {
  const transport = connection(options)
  const cloud = options.syncProvider === 'cloudflare'
  if (options.encrypted && !options.passphrase.trim()) throw new Error('Введите пароль Resona')

  progress(cloud ? 'Подключаемся к Cloudflare Worker' : 'Проверяем приватность репозитория GitHub')
  await transport.verifyConnection()
  const stateKey = transport.identity
  const baseline = (await store.readState(stateKey)) ?? { revisions: {} }

  for (let attempt = 0; attempt < 5; attempt++) {
    progress(
      cloud
        ? 'Сравниваем локальную библиотеку с Cloudflare'
        : 'Сравниваем локальную библиотеку с GitHub',
    )
    const local = await readLocal(store, options.audio)
    const localSettings = store.settings
      ? (JSON.parse(canonical(store.settings.sanitize(store.settings.read()))) as SyncSettings)
      : undefined
    let head = await transport.head(
      mode
        ? false
        : (local.size > 0 || localSettings !== undefined) &&
            Object.keys(baseline.revisions).length === 0,
    )
    if (mode === 'existing' && !head?.manifest)
      throw new Error(
        cloud
          ? 'В библиотеке Cloudflare нет архива Resona. Проверьте ID или создайте новый архив.'
          : 'В репозитории нет архива Resona. Проверьте owner/name или создайте новый архив.',
      )
    if (mode === 'new') {
      if (head?.manifest)
        throw new Error(
          cloud
            ? 'В библиотеке Cloudflare уже есть архив Resona. Выберите восстановление существующего архива.'
            : 'В репозитории уже есть архив Resona. Выберите восстановление существующего архива.',
        )
      if (!head) head = await transport.head(true)
      if (head?.manifest)
        throw new Error(
          cloud
            ? 'В библиотеке Cloudflare уже есть архив Resona. Выберите восстановление существующего архива.'
            : 'В репозитории уже есть архив Resona. Выберите восстановление существующего архива.',
        )
    }
    if (!head && !local.size && localSettings === undefined && !Object.keys(baseline.revisions).length)
      return { pulled: 0, pushed: 0 }

    const manifestBlob = head?.manifest ? await transport.readBlob(head.manifest) : undefined
    const envelope = await Envelope.open(options.encrypted, options.passphrase, manifestBlob)
    const manifest = manifestBlob
      ? readManifest(envelope.unpack(manifestBlob, 'manifest'))
      : { items: new Map<string, Version>(), objectArchive: [], settings: undefined }
    const remoteSettings =
      manifest.settings === undefined
        ? undefined
        : store.settings
          ? store.settings.sanitize(manifest.settings)
          : manifest.settings
    let settings = remoteSettings
    if (localSettings !== undefined) {
      if (remoteSettings === undefined) {
        if (mode !== 'existing') settings = localSettings
      } else if (baseline.settings === undefined) {
        settings = remoteSettings
      } else {
        settings = { ...remoteSettings }
        for (const key of new Set([
          ...Object.keys(localSettings),
          ...Object.keys(remoteSettings),
          ...Object.keys(baseline.settings),
        ])) {
          const left = key in localSettings ? hash(canonical(localSettings[key])) : undefined
          const right = key in remoteSettings ? hash(canonical(remoteSettings[key])) : undefined
          if (left !== baseline.settings[key] && right === baseline.settings[key]) {
            if (left === undefined) delete settings[key]
            else settings[key] = localSettings[key]
          }
        }
      }
    }
    const settingsChanged = canonical(settings) !== canonical(remoteSettings)
    const remote = manifest.items
    if (options.audio) await protectOrphanAudio(store, local, remote)
    if (Object.keys(baseline.revisions).some((id) => !remote.has(id))) {
      throw new Error(
        cloud
          ? 'В Cloudflare отсутствуют ранее синхронизированные записи Resona'
          : 'В GitHub отсутствуют ранее синхронизированные записи Resona',
      )
    }
    const archive = archiveObjects(local, remote, manifest.objectArchive)
    const merged = merge(local, remote, baseline)
    suppressRemovedObjects(merged, archive)
    const archiveChanged = canonical(archive.objectArchive) !== canonical(manifest.objectArchive)
    const pushed = [...merged].filter(([id, entry]) => changed(remote.get(id), entry)).length
    if (pushed || archiveChanged || settingsChanged || mode === 'new') {
      progress(cloud ? 'Сохраняем изменения в Cloudflare' : 'Сохраняем изменения в GitHub')
      const didWriteAudio = fileProgress(
        cloud ? 'Загружаем аудио в Cloudflare' : 'Загружаем аудио в GitHub',
        progress,
      )
      const objects = new Set<string>()
      const uploaded = new Map<string, string>()
      for (const entry of merged.values()) {
        for (const [name, file] of entry.audio) {
          if (file.sha) continue
          let sha = uploaded.get(file.hash)
          if (!sha) {
            const bytes = await store.readAudio(file.source!, name)
            if (bytes.length > audioLimit || hash(bytes) !== file.hash) {
              throw new Error('Локальное аудио изменилось во время синхронизации. Запустите её ещё раз')
            }
            sha = await transport.writeBlob(envelope.pack(bytes, 'audio'))
            didWriteAudio()
            uploaded.set(file.hash, sha)
            objects.add(sha)
          }
          file.sha = sha
        }
      }
      const payload = {
        version: 1,
        ...(settings !== undefined ? { settings } : {}),
        ...(archive.objectArchive.length ? { objectArchive: archive.objectArchive } : {}),
        items: [...merged.values()].map(({ item, audio }) => [
          item,
          [...audio].map(([name, f]) => [name, f.hash, f.sha]),
        ]),
      }
      const manifest = await transport.writeBlob(
        envelope.pack(Buffer.from(canonical(payload)), 'manifest'),
      )
      if (!(await transport.publish(head!, manifest, [...objects]))) continue
    }

    progress('Сохраняем изменения на этом устройстве')
    const didReadAudio = fileProgress(
      cloud ? 'Получаем аудио из Cloudflare' : 'Получаем аудио из GitHub',
      progress,
    )
    let completed = 0
    const didReadItem =
      mode === 'existing'
        ? () => {
            completed++
            if (completed === merged.size)
              progress(
                `${cloud ? 'Восстанавливаем записи из Cloudflare' : 'Восстанавливаем записи из GitHub'} · записей: ${completed}/${merged.size}`,
              )
          }
        : undefined
    const pulled = await apply(
      store,
      transport,
      envelope,
      local,
      merged,
      options.audio,
      didReadAudio,
      didReadItem,
    )
    if (settings !== undefined && localSettings !== undefined)
      store.settings!.apply(settings, localSettings)
    await store.writeState(stateKey, {
      ...(settings !== undefined && store.settings
        ? {
            settings: Object.fromEntries(
              Object.entries(settings).map(([key, value]) => [key, hash(canonical(value))]),
            ),
          }
        : {}),
      revisions: Object.fromEntries([...merged].map(([id, entry]) => [id, entry.revision])),
    })
    return { pulled, pushed }
  }

  throw new Error(
    cloud
      ? 'Архив Cloudflare продолжает меняться. Запустите синхронизацию ещё раз'
      : 'Ветка GitHub продолжает меняться. Запустите синхронизацию ещё раз',
  )
}
