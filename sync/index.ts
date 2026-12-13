import { repositoryName, validRepository } from './repository.ts'
import { createHash } from 'node:crypto'
import { Envelope } from './crypto.ts'
import { GitHub, GitHubError, isSha } from './github.ts'

export interface SyncOptions {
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

export interface SyncState {
  revisions: Record<string, string>
}

export interface SyncStore {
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

function readManifest(bytes: Buffer): Map<string, Version> {
  let manifest: { version: number; items: [SyncItem, [string, string, string][]][] }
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
  return items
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
  github: GitHub,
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
        const bytes = envelope.unpack(await github.readBlob(file.sha!), 'audio')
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

function connection(options: SyncOptions) {
  const repo = repositoryName(options.repo).toLowerCase()
  if (!validRepository(repo)) {
    throw new Error('Укажите репозиторий в формате owner/name')
  }
  if (!options.token.trim()) throw new Error('Укажите токен GitHub')
  return new GitHub(repo, options.token.trim())
}

export async function checkConnection(options: SyncOptions): Promise<string> {
  const github = connection(options)
  try {
    await github.verifyPrivate()
    const head = await github.head(false)
    const permissions =
      github.writeLimit ??
      'Для синхронизации токену нужно право Contents: Read and write. Проверка подтвердила чтение.'
    if (!head?.manifest) {
      const status = head ? 'Архив Resona ещё не создан.' : 'Репозиторий пока пуст.'
      if (options.encrypted && !options.passphrase.trim()) {
        throw new Error(
          `Приватный репозиторий доступен. ${status} Введите фразу шифрования перед первой синхронизацией.`,
        )
      }
      const mode = options.encrypted
        ? 'Фразу можно проверить после первой синхронизации.'
        : 'Выбран открытый режим.'
      return `Приватный репозиторий доступен. ${status} ${mode} ${permissions}`
    }
    const bytes = await github.readBlob(head.manifest)
    if (Envelope.isEncrypted(bytes) !== options.encrypted) {
      throw new Error(
        Envelope.isEncrypted(bytes)
          ? 'Архив Resona зашифрован. Включите шифрование и введите фразу.'
          : 'Архив Resona хранится в открытом виде. Для подключения выберите открытый режим.',
      )
    }
    const envelope = await Envelope.open(options.encrypted, options.passphrase, bytes)
    readManifest(envelope.unpack(bytes, 'manifest'))
    const status = options.encrypted ? 'Фраза шифрования подошла.' : 'Архив читается в открытом режиме.'
    return `Приватный репозиторий доступен. ${status} ${permissions}`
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

export async function readArchive(bytes: Buffer, passphrase: string) {
  const envelope = await Envelope.open(Envelope.isEncrypted(bytes), passphrase, bytes)
  const versions = readManifest(envelope.unpack(bytes, 'manifest'))
  return {
    items: [...versions.values()].map(({ item }) => item),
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

async function restore(
  options: SyncOptions,
  store: SyncStore,
  github: GitHub,
  progress: (message: string) => void,
): Promise<{ pulled: number; pushed: number }> {
  progress('Читаем архив Resona из GitHub')
  const head = await github.head(false)
  if (!head?.manifest)
    throw new Error('В репозитории нет архива Resona. Проверьте owner/name или создайте новый архив.')
  const bytes = await github.readBlob(head.manifest)
  const envelope = await Envelope.open(options.encrypted, options.passphrase, bytes)
  const remote = readManifest(envelope.unpack(bytes, 'manifest'))
  const local = await readLocal(store, options.audio)
  // Retries may contain matching restored records, but never unrelated local work.
  for (const [id, entry] of local) {
    const archived = remote.get(id)
    if (
      !archived ||
      archived.revision !== entry.revision ||
      [...entry.audio].some(([name, file]) => archived.audio.get(name)?.hash !== file.hash)
    ) {
      throw new Error(
        'Локальная библиотека отличается от архива Resona. Для восстановления выберите пустую библиотеку или используйте обычную синхронизацию.',
      )
    }
  }
  // An interrupted download can leave chunks before its record was saved.
  // Validate those chunks as well before apply can replace any existing file.
  if (options.audio) {
    for (const [id, entry] of remote) {
      if (local.has(id) || entry.item.deleted) continue
      for (const name of await store.listAudio(id)) {
        if (!audioName.test(name)) throw new Error('Некорректное имя аудиофайла Resona')
        const checksum = store.audioDigest
          ? await store.audioDigest(id, name)
          : hash(await store.readAudio(id, name))
        if (entry.audio.get(name)?.hash !== checksum) {
          throw new Error(
            'Локальное аудио отличается от архива Resona. Для восстановления выберите пустую библиотеку или используйте обычную синхронизацию.',
          )
        }
      }
    }
  }
  let completed = 0
  let last = Date.now()
  progress(`Восстанавливаем записи из GitHub · записей: 0/${remote.size}`)
  const didReadItem = () => {
    completed++
    if (completed === remote.size || Date.now() - last >= 1500) {
      progress(`Восстанавливаем записи из GitHub · записей: ${completed}/${remote.size}`)
      last = Date.now()
    }
  }
  const pulled = await apply(
    store,
    github,
    envelope,
    local,
    remote,
    options.audio,
    fileProgress('Получаем аудио из GitHub', progress),
    didReadItem,
  )
  await store.writeState(github.identity, {
    revisions: Object.fromEntries([...remote].map(([id, entry]) => [id, entry.revision])),
  })
  return { pulled, pushed: 0 }
}

export async function synchronize(
  options: SyncOptions,
  store: SyncStore,
  progress: (message: string) => void,
  mode?: SyncSetupMode,
): Promise<{ pulled: number; pushed: number }> {
  const github = connection(options)
  if (options.encrypted && !options.passphrase.trim())
    throw new Error('Введите отдельную фразу шифрования')

  progress('Проверяем приватность репозитория GitHub')
  await github.verifyPrivate()
  if (mode === 'existing') return restore(options, store, github, progress)
  const stateKey = github.identity
  const baseline = (await store.readState(stateKey)) ?? { revisions: {} }

  for (let attempt = 0; attempt < 5; attempt++) {
    progress('Сравниваем локальную библиотеку с GitHub')
    const local = await readLocal(store, options.audio)
    let head = await github.head(
      mode === 'new' ? false : local.size > 0 && Object.keys(baseline.revisions).length === 0,
    )
    if (mode === 'new') {
      if (head?.manifest)
        throw new Error(
          'В репозитории уже есть архив Resona. Выберите восстановление существующего архива.',
        )
      if (!head) head = await github.head(true)
      if (head?.manifest)
        throw new Error(
          'В репозитории уже есть архив Resona. Выберите восстановление существующего архива.',
        )
    }
    if (!head && !local.size && !Object.keys(baseline.revisions).length) return { pulled: 0, pushed: 0 }

    const manifestBlob = head?.manifest ? await github.readBlob(head.manifest) : undefined
    const envelope = await Envelope.open(options.encrypted, options.passphrase, manifestBlob)
    const remote = manifestBlob
      ? readManifest(envelope.unpack(manifestBlob, 'manifest'))
      : new Map<string, Version>()
    if (Object.keys(baseline.revisions).some((id) => !remote.has(id))) {
      throw new Error('В GitHub отсутствуют ранее синхронизированные записи Resona')
    }
    const merged = merge(local, remote, baseline)
    const pushed = [...merged].filter(([id, entry]) => changed(remote.get(id), entry)).length
    if (pushed || mode === 'new') {
      progress('Сохраняем изменения в GitHub')
      const didWriteAudio = fileProgress('Загружаем аудио в GitHub', progress)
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
            sha = await github.writeBlob(envelope.pack(bytes, 'audio'))
            didWriteAudio()
            uploaded.set(file.hash, sha)
            objects.add(sha)
          }
          file.sha = sha
        }
      }
      const payload = {
        version: 1,
        items: [...merged.values()].map(({ item, audio }) => [
          item,
          [...audio].map(([name, f]) => [name, f.hash, f.sha]),
        ]),
      }
      const manifest = await github.writeBlob(
        envelope.pack(Buffer.from(canonical(payload)), 'manifest'),
      )
      if (!(await github.publish(head!, manifest, [...objects]))) continue
    }

    progress('Сохраняем изменения на этом устройстве')
    const didReadAudio = fileProgress('Получаем аудио из GitHub', progress)
    const pulled = await apply(store, github, envelope, local, merged, options.audio, didReadAudio)
    await store.writeState(stateKey, {
      revisions: Object.fromEntries([...merged].map(([id, entry]) => [id, entry.revision])),
    })
    return { pulled, pushed }
  }

  throw new Error('Ветка GitHub продолжает меняться. Запустите синхронизацию ещё раз')
}
