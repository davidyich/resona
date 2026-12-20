import {
  createCipheriv,
  createDecipheriv,
  createHash,
  createHmac,
  randomBytes,
  randomUUID,
  timingSafeEqual,
} from 'node:crypto'
import {
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmdirSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs'
import { join, relative } from 'node:path'
import { writeFile, unlink } from 'node:fs/promises'
import { setImmediate } from 'node:timers/promises'
import { Envelope } from '../sync/crypto'
import type { LibraryProtection } from './domain'
import { t } from './i18n'
import { managedTranscriptFile, transcriptFilename } from './readable-transcript'

export interface Keychain {
  isAsyncEncryptionAvailable(): Promise<boolean>
  encryptStringAsync(s: string): Promise<Buffer>
  decryptStringAsync(b: Buffer): Promise<{ result: string; shouldReEncrypt: boolean }>
}
export class KeyStoreUnavailable extends Error {
  constructor() {
    super(
      t(
        'Нет доступа к системному хранилищу ключей. Проверьте разрешение и повторите попытку.',
        'System key storage is unavailable. Check access and try again.',
      ),
    )
  }
}
export class PasswordError extends Error {
  constructor() {
    super(
      t('Неверный пароль или повреждён ключ библиотеки.', 'Incorrect password or damaged library key.'),
    )
  }
}

const localPrefix = Buffer.from('resona/local-key/1\0')
const starts = (data: Buffer, prefix: Buffer) => data.subarray(0, prefix.length).equals(prefix)
const journal = '.resona-convert'
export const uuid = /^[a-f\d]{8}-(?:[a-f\d]{4}-){3}[a-f\d]{12}$/i
export const filename = /^(mic|system)-\d{6}\.flac$/
const recordingFile = (name: string) =>
  filename.test(name) ||
  (/^attachment-.+\.(bin|thumb)$/.test(name) && uuid.test(name.slice(11, name.lastIndexOf('.'))))
const metadata = (name: string) =>
  uuid.test(name) || /^(settings|digest-(daily|weekly)|sync-[a-f0-9]{64})$/.test(name)
const transcript = (name: string) => {
  const parts = name.split('/')
  return parts.length === 2 && uuid.test(parts[0]) && parts[1] === transcriptFilename
}
const markdown = (name: string) =>
  name.startsWith('Objects/') &&
  name.endsWith('.md') &&
  name.split('/').every((part) => !!part && part !== '.' && part !== '..' && !part.includes('\\'))
const managedMarkdown = (name: string) =>
  markdown(name) &&
  /^Objects\/(?:person|project|term|fact|task|file|link|custom-.+-[a-f0-9]{16})\/[^/]+--resona-[a-f0-9]{16}\.md$/.test(
    name,
  )
// A Markdown path contains the object's title and may include a user-defined
// type. Store both inside the authenticated payload, under an opaque filename.
const privateObject = (name: string) =>
  'Objects/resona-' + createHash('sha256').update(name).digest('hex')
const pathFor = (root: string, name: string, encrypted: boolean) =>
  join(
    root,
    encrypted
      ? (managedMarkdown(name) ? privateObject(name) : name) + '.box'
      : name + (/\.(flac|md|bin|thumb|txt)$/.test(name) ? '' : '.json'),
  )

function atomic(path: string, data: Buffer) {
  const tmp = path + '.' + randomUUID() + '.tmp'
  try {
    writeFileSync(tmp, data, { mode: 0o600, flag: 'wx', flush: true })
    renameSync(tmp, path)
  } finally {
    if (existsSync(tmp)) unlinkSync(tmp)
  }
}
function seal(key: Buffer, name: string, raw: Buffer) {
  if (managedMarkdown(name))
    return seal(key, privateObject(name), Buffer.concat([Buffer.from(name + '\0'), raw]))
  const nonce = randomBytes(12)
  const cipher = createCipheriv('aes-256-gcm', key, nonce)
  cipher.setAAD(Buffer.from('resona/1/' + name))
  const data = Buffer.concat([cipher.update(raw), cipher.final()])
  return Buffer.concat([nonce, cipher.getAuthTag(), data])
}
function unseal(key: Buffer, name: string, data: Buffer): Buffer {
  if (managedMarkdown(name)) {
    const bytes = unseal(key, privateObject(name), data)
    const header = Buffer.from(name + '\0')
    if (!starts(bytes, header)) throw inconsistent()
    return bytes.subarray(header.length)
  }
  const dec = createDecipheriv('aes-256-gcm', key, data.subarray(0, 12))
  dec.setAAD(Buffer.from('resona/1/' + name))
  dec.setAuthTag(data.subarray(12, 28))
  return Buffer.concat([dec.update(data.subarray(28)), dec.final()])
}
// Keep the OS envelope compatible with 0.1.16. Only explicit opt-in creates a key.
// A new envelope must round-trip before it can replace the source files.
async function protect(key: Buffer, safe: Keychain) {
  try {
    if (!(await safe.isAsyncEncryptionAvailable())) throw new KeyStoreUnavailable()
    const envelope = await safe.encryptStringAsync(key.toString('base64'))
    const check = await safe.decryptStringAsync(envelope)
    if (!timingSafeEqual(Buffer.from(check.result, 'base64'), key)) throw new KeyStoreUnavailable()
    return envelope
  } catch {
    throw new KeyStoreUnavailable()
  }
}
async function systemKey(safe: Keychain, data: Buffer, path?: string) {
  let value
  try {
    if (!(await safe.isAsyncEncryptionAvailable())) throw new KeyStoreUnavailable()
    value = await safe.decryptStringAsync(data)
  } catch {
    throw new KeyStoreUnavailable()
  }
  const key = Buffer.from(value.result, 'base64')
  if (key.length !== 32) throw new KeyStoreUnavailable()
  if (value.shouldReEncrypt && path) atomic(path, await protect(key, safe))
  return key
}

// A pre-existing library may have a different random key than the verified
// archive. Wrap its key locally instead of re-encrypting audio or Git history.
const recoveryFile = '.resona-recovery'
function readRecovery(root: string) {
  const file = join(root, recoveryFile)
  const info = lstatSync(file, { throwIfNoEntry: false })
  if (!info) return
  if (!info.isFile() || info.size > 32768) throw new PasswordError()
  const record = JSON.parse(readFileSync(file, 'utf8'))
  if (record?.version !== 1 || typeof record.wrapped !== 'string' || typeof record.copy !== 'string')
    throw new PasswordError()
  return { wrapped: Buffer.from(record.wrapped, 'base64'), copy: Buffer.from(record.copy, 'base64') }
}
const copyContext = (wrapped: Buffer) =>
  'recovery/1/' + createHash('sha256').update(wrapped).digest('hex')

// Authenticate an existing record before allowing any repair, cleanup or writes.
function authenticateKey(root: string, key: Buffer) {
  if (key.length !== 32) throw new PasswordError()
  const sample = existsSync(join(root, 'settings.box'))
    ? 'settings'
    : readdirSync(root)
        .find((n) => n.endsWith('.box') && metadata(n.slice(0, -4)))
        ?.slice(0, -4)
  if (!sample) throw new PasswordError()
  const path = pathFor(root, sample, true)
  if (!lstatSync(path).isFile()) throw new PasswordError()
  const bytes = readFileSync(path)
  try {
    unseal(key, sample, bytes)
  } catch {
    throw new PasswordError()
  }
  return key
}

async function recoveryKey(root: string, password: string) {
  if (typeof password !== 'string' || !password.trim() || password.length > 4096)
    throw new PasswordError()
  // Keep the original recovery key usable even if an older backup lacks the wrapper.
  const direct = Buffer.from(password, 'base64url')
  if (direct.length === 32 && direct.toString('base64url') === password) {
    try {
      return authenticateKey(root, direct)
    } catch {
      direct.fill(0)
    }
  }
  try {
    const saved = readRecovery(root)
    if (!saved) throw new PasswordError()
    const envelope = await Envelope.open(true, password, saved.wrapped)
    return authenticateKey(root, envelope.unpack(saved.wrapped, 'local-recovery'))
  } catch {
    throw new PasswordError()
  }
}

const inconsistent = () =>
  Error(
    t(
      'Проверьте файлы библиотеки. Преобразование не завершено.',
      'Check the library files. Conversion is incomplete.',
    ),
  )
function files(root: string, encrypted: boolean, includeAudio = true, key?: Buffer) {
  const names: string[] = []
  function add(name: string, file: string, regular: boolean) {
    if (!regular || pathFor(root, name, encrypted) !== file) throw inconsistent()
    names.push(name)
  }
  for (const item of readdirSync(root, { withFileTypes: true })) {
    const file = item.name
    if (file === 'Objects' && includeAudio) {
      function collect(dir: string) {
        if (!lstatSync(join(root, dir)).isDirectory()) throw inconsistent()
        for (const item of readdirSync(join(root, dir), { withFileTypes: true })) {
          const name = dir + '/' + item.name
          if (/^Objects\/resona-[a-f0-9]{64}\.box$/.test(name)) {
            if (!key || !item.isFile()) throw inconsistent()
            const file = join(root, name)
            const bytes = unseal(key, name.slice(0, -4), readFileSync(file))
            const end = bytes.indexOf(0)
            const original = bytes.subarray(0, end).toString('utf8')
            if (end < 0 || !managedMarkdown(original)) throw inconsistent()
            add(original, file, true)
          } else if (
            item.isDirectory() &&
            /^Objects\/(?:person|project|term|fact|task|file|link|custom-.+-[a-f0-9]{16})$/.test(name)
          )
            collect(name)
          else if (managedMarkdown(name.replace(/\.box$/, '')))
            add(name.replace(/\.box$/, ''), join(root, name), item.isFile())
        }
      }
      collect(file)
    } else if (uuid.test(file)) {
      if (!item.isDirectory()) throw inconsistent()
      // Keep opening the library proportional to record count, not the number of FLAC chunks.
      if (!includeAudio) continue
      names.push(...recordingFiles(root, file, encrypted))
    } else if (file.endsWith('.box') || file.endsWith('.json')) {
      const name = file.replace(/\.(box|json)$/, '')
      if (!encrypted && file.endsWith('.box') && metadata(name)) throw new KeyStoreUnavailable()
      if (metadata(name)) add(name, join(root, file), item.isFile())
      else if (file.endsWith('.box')) throw inconsistent()
    }
  }
  return names
}

function recordingFiles(root: string, id: string, encrypted: boolean) {
  const directory = join(root, id)
  try {
    if (!lstatSync(directory).isDirectory()) throw inconsistent()
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return []
    throw error
  }
  const names: string[] = []
  for (const item of readdirSync(directory, { withFileTypes: true })) {
    const name = item.name.replace(/\.box$/, '')
    const key = id + '/' + name
    const path = join(directory, item.name)
    if (!encrypted && item.name === transcriptFilename) {
      if (item.isFile() && managedTranscriptFile(path, id)) names.push(key)
    } else if (recordingFile(name)) {
      if (!item.isFile() || pathFor(root, key, encrypted) !== path) throw inconsistent()
      names.push(key)
    }
  }
  return names
}

// Until master.key changes, the original format is authoritative. After the atomic
// switch the other copies can be removed, including after a crash during cleanup.
function recover(root: string, encrypted: boolean) {
  const path = join(root, journal)
  if (!existsSync(path)) return
  const names: string[] = JSON.parse(readFileSync(path, 'utf8'))
  if (!Array.isArray(names)) throw inconsistent()
  for (const name of names) {
    if (typeof name !== 'string') throw inconsistent()
    if (transcript(name)) {
      const [id] = name.split('/')
      if (!lstatSync(join(root, id)).isDirectory()) throw inconsistent()
      // Derived copies are removed after the key commit, never duplicated as .box.
      const plain = pathFor(root, name, false)
      if ((!encrypted || existsSync(plain)) && !managedTranscriptFile(plain, id)) throw inconsistent()
      continue
    }
    if (managedMarkdown(name)) {
      const parts = name.split('/')
      for (let i = 1; i < parts.length; i++)
        if (!lstatSync(join(root, ...parts.slice(0, i))).isDirectory()) throw inconsistent()
    } else if (!metadata(name)) {
      const parts = name.split('/')
      if (
        parts.length !== 2 ||
        !uuid.test(parts[0]) ||
        !recordingFile(parts[1]) ||
        !lstatSync(join(root, parts[0])).isDirectory()
      )
        throw inconsistent()
    }
    if (!lstatSync(pathFor(root, name, encrypted)).isFile()) throw inconsistent()
  }
  for (const name of names) {
    if (transcript(name)) {
      if (encrypted) {
        const plain = pathFor(root, name, false)
        if (existsSync(plain)) unlinkSync(plain)
      }
      continue
    }
    const other = pathFor(root, name, !encrypted)
    if (existsSync(other)) {
      if (!lstatSync(other).isFile()) throw inconsistent()
      unlinkSync(other)
    }
  }
  unlinkSync(path)
  if (encrypted) {
    const directories = new Set(names.filter(managedMarkdown).map((name) => name.split('/')[1]))
    for (const dir of directories) {
      // Only remove an empty generated directory. User files are never moved.
      try {
        rmdirSync(join(root, 'Objects', dir))
      } catch {
        /* not empty or already removed */
      }
    }
  }
}

export class LibraryStorage {
  #key?: Buffer
  #sharedPassword?: string
  #busy = false
  #pendingWrites = 0
  #root: string
  get root() {
    return this.#root
  }
  get encrypted() {
    return !!this.#key
  }
  get protection(): LibraryProtection {
    return this.mode
  }
  private constructor(
    root: string,
    private mode: LibraryProtection,
    private safe: Keychain,
    key?: Buffer,
    private readonly readOnly = false,
  ) {
    this.#root = root
    this.#key = key
  }
  static protection(root: string): LibraryProtection {
    const path = join(root, 'master.key')
    if (!existsSync(path)) return 'plain'
    const data = readFileSync(path)
    return starts(data, localPrefix) ? 'plain' : 'system'
  }
  static hasRecovery(root: string) {
    return existsSync(join(root, recoveryFile))
  }
  // Old installations stored the archive password inside encrypted settings.
  // After an authenticated unlock, bind it to the existing data key. Nothing
  // else is opened for writing, including the OS envelope and audio files.
  static async linkLegacyArchive(root: string, safe: Keychain, localPassword?: string) {
    if (this.protection(root) === 'plain' || this.hasRecovery(root)) return false
    const source = await this.load(root, safe, localPassword, true)
    if (!source.#key || !existsSync(join(root, 'settings.box'))) return false
    const settings = source.read('settings')
    const { repo, encrypted, keys } = JSON.parse(settings.toString())
    const password = keys?.passphrase
    if (
      !repo ||
      !encrypted ||
      typeof password !== 'string' ||
      !password.trim() ||
      password === source.recoveryPassword()
    )
      return false
    const master = readFileSync(join(root, 'master.key'))
    const writer = new LibraryStorage(root, source.mode, safe, source.#key)
    await writer.writeRecovery(password, () => {
      if (
        this.hasRecovery(root) ||
        !readFileSync(join(root, 'master.key')).equals(master) ||
        !source.read('settings').equals(settings)
      )
        throw inconsistent()
    })
    return true
  }
  static async open(root: string, safe: Keychain, password?: string) {
    return this.load(root, safe, password, false)
  }
  private testProfile?: string
  // Bind the protected unlock to this local library, not the app version.
  // Never reuse it across a replacement, a password change or a new master key.
  private static testCache(root: string, profile: string) {
    const identity = createHash('sha256').update(root).digest('hex')
    const fingerprint = createHash('sha256')
    for (const name of ['.resona-library', 'master.key', recoveryFile]) {
      const file = join(root, name)
      const info = lstatSync(file, { throwIfNoEntry: false })
      if (info && (!info.isFile() || info.size > 32768)) throw inconsistent()
      fingerprint.update(name)
      if (info) fingerprint.update(readFileSync(file))
    }
    const dir = join(profile, 'unlocks')
    const info = lstatSync(dir, { throwIfNoEntry: false })
    if (info && !info.isDirectory()) throw inconsistent()
    return { dir, file: join(dir, identity), fingerprint: fingerprint.digest('hex') }
  }
  static async rememberedTestKey(
    root: string,
    profile: string,
    safe: Keychain,
  ): Promise<string | undefined> {
    try {
      if (!existsSync(join(root, 'master.key'))) return
      const cache = this.testCache(root, profile)
      const file = lstatSync(cache.file, { throwIfNoEntry: false })
      if (!file?.isFile() || file.size > 32768 || !(await safe.isAsyncEncryptionAvailable())) return
      const saved = JSON.parse((await safe.decryptStringAsync(readFileSync(cache.file))).result)
      if (saved.fingerprint !== cache.fingerprint || typeof saved.key !== 'string') return
      const key = Buffer.from(saved.key, 'base64url')
      if (key.length !== 32) return
      authenticateKey(root, key)
      return key.toString('base64url')
    } catch {
      return undefined
    }
  }
  private async rememberUnlock() {
    if (!this.testProfile) return
    try {
      const cache = LibraryStorage.testCache(this.root, this.testProfile)
      if (!this.#key) {
        if (lstatSync(cache.file, { throwIfNoEntry: false })?.isFile()) unlinkSync(cache.file)
        return
      }
      if (!(await this.safe.isAsyncEncryptionAvailable())) return
      const envelope = await this.safe.encryptStringAsync(
        JSON.stringify({
          fingerprint: cache.fingerprint,
          key: this.#key.toString('base64url'),
        }),
      )
      mkdirSync(cache.dir, { recursive: true, mode: 0o700 })
      atomic(cache.file, envelope)
      if (this.mode === 'recovered') this.mode = 'system'
    } catch {
      /* No plaintext fallback when the OS key store is unavailable. */
    }
  }
  static async openTest(
    root: string,
    profile: string,
    safe: Keychain,
    password?: string,
    readOnly = false,
  ) {
    const remembered =
      password === undefined ? await this.rememberedTestKey(root, profile, safe) : undefined
    const storage = await this.load(root, safe, password ?? remembered, readOnly, true)
    storage.testProfile = profile
    if (remembered) storage.mode = 'system'
    else if (storage.#key && storage.mode !== 'plain') {
      authenticateKey(root, storage.#key)
      await storage.rememberUnlock()
    }
    return storage
  }
  // The regular app can be recording or migrating its library. Never perform
  // recovery, key rotation or legacy conversions on its behalf.
  static async preview(root: string, profile: string, id: string, safe: Keychain, password?: string) {
    if (!uuid.test(id)) throw inconsistent()
    const source = await this.openTest(root, profile, safe, password, true)
    // The overlay uses a separate derived key. A new source key gets a
    // distinct workspace, never a plaintext copy of the protected entries.
    const key = source.#key
      ? createHmac('sha256', source.#key)
          .update('resona/test/1/' + id)
          .digest()
      : undefined
    const folder = key ? id + '-' + createHash('sha256').update(key).digest('hex').slice(0, 16) : id
    const base = join(profile, 'previews')
    const local = join(base, folder)
    for (const dir of [base, local]) {
      if (!existsSync(dir)) mkdirSync(dir, { mode: 0o700 })
      if (!lstatSync(dir).isDirectory()) throw inconsistent()
    }
    return { source, storage: new LibraryStorage(local, source.mode, safe, key) }
  }
  private static async load(
    root: string,
    safe: Keychain,
    password: string | undefined,
    readOnly: boolean,
    test = false,
  ) {
    if (readOnly) {
      if (!lstatSync(root).isDirectory() || existsSync(join(root, journal))) throw inconsistent()
    } else mkdirSync(root, { recursive: true, mode: 0o700 })
    const path = join(root, 'master.key')
    if (readOnly && existsSync(path) && !lstatSync(path).isFile()) throw inconsistent()
    const data = existsSync(path) ? readFileSync(path) : undefined
    const legacyLocal = data && starts(data, localPrefix)
    let key: Buffer | undefined
    let mode: LibraryProtection = 'plain'
    if (password !== undefined) {
      key = await recoveryKey(root, password)
      mode = 'recovered'
    } else if (data) {
      if (legacyLocal) {
        key = data.subarray(localPrefix.length)
        if (key.length !== 32) throw inconsistent()
      } else {
        mode = 'system'
        key = await systemKey(safe, data, readOnly || test ? undefined : path)
      }
    }
    if (readOnly) return new LibraryStorage(root, mode, safe, key, true)
    recover(root, !!key)
    const storage = new LibraryStorage(root, mode, safe, key)
    if (key && !legacyLocal) {
      try {
        const saved = readRecovery(root)
        if (saved)
          storage.#sharedPassword = unseal(key, copyContext(saved.wrapped), saved.copy).toString('utf8')
      } catch {
        // A damaged optional recovery file must never prevent an OS unlock.
      }
    }
    if (legacyLocal) await storage.convert()
    return storage
  }
  recoveryPassword() {
    if (!this.#key) throw inconsistent()
    return this.#sharedPassword ?? this.#key.toString('base64url')
  }
  async useArchivePassword(password: string) {
    return this.writeRecovery(password)
  }
  private async writeRecovery(password: string, beforeCommit?: () => void) {
    if (!this.#key || this.recoveryPassword() === password) return
    if (!password.trim() || password.length > 4096) throw new PasswordError()
    this.assertWritable()
    const key = this.#key
    const file = join(this.root, recoveryFile)
    const envelope = await Envelope.open(true, password)
    const wrapped = envelope.pack(key, 'local-recovery')
    const copy = seal(key, copyContext(wrapped), Buffer.from(password))
    if (
      !timingSafeEqual(envelope.unpack(wrapped, 'local-recovery'), key) ||
      unseal(key, copyContext(wrapped), copy).toString('utf8') !== password
    )
      throw new PasswordError()
    this.assertWritable()
    if (this.#key !== key || file !== join(this.root, recoveryFile)) throw inconsistent()
    beforeCommit?.()
    atomic(
      file,
      Buffer.from(
        JSON.stringify({
          version: 1,
          wrapped: wrapped.toString('base64'),
          copy: copy.toString('base64'),
        }),
      ),
    )
    this.#sharedPassword = password
    await this.rememberUnlock()
  }
  records() {
    return files(this.root, this.encrypted, false).filter((name) => uuid.test(name))
  }
  managedFiles() {
    this.assertWritable()
    if (!lstatSync(this.root).isDirectory()) throw inconsistent()
    const names = files(this.root, this.encrypted, true, this.#key).map((name) =>
      relative(this.root, this.path(name)).split('\\').join('/'),
    )
    const key = join(this.root, 'master.key')
    try {
      if (!lstatSync(key).isFile()) throw inconsistent()
      names.push('master.key')
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error
    }
    const recovery = lstatSync(join(this.root, recoveryFile), { throwIfNoEntry: false })
    if (recovery) {
      if (!recovery.isFile()) throw inconsistent()
      names.push(recoveryFile)
    }
    return names.sort()
  }
  removeRecording(id: string) {
    this.assertWritable()
    if (!uuid.test(id)) throw inconsistent()
    for (const name of recordingFiles(this.root, id, this.encrypted)) unlinkSync(this.path(name))
    try {
      rmdirSync(join(this.root, id))
    } catch (error) {
      if (!['ENOENT', 'ENOTEMPTY', 'EEXIST'].includes((error as NodeJS.ErrnoException).code ?? ''))
        throw error
    }
  }
  async relocate(move: (files: string[]) => Promise<string>) {
    this.assertWritable()
    if (this.#pendingWrites) throw inconsistent()
    const names = this.managedFiles()
    this.#busy = true
    try {
      const root = await move(names)
      if (typeof root !== 'string' || !lstatSync(root).isDirectory()) throw inconsistent()
      this.#root = root
    } finally {
      this.#busy = false
    }
  }
  async erase(remove: (files: string[]) => Promise<void>) {
    this.assertWritable()
    if (this.#pendingWrites) throw inconsistent()
    const names = this.managedFiles()
    this.#busy = true
    try {
      await remove(names)
    } catch (error) {
      this.#busy = false
      throw error
    }
    // Keep a successfully erased profile read-only until the application exits.
  }
  path(name: string) {
    return pathFor(this.root, name, this.encrypted)
  }
  read(name: string) {
    if (this.readOnly && (!lstatSync(this.path(name)).isFile() || existsSync(join(this.root, journal))))
      throw inconsistent()
    const data = readFileSync(this.path(name))
    return this.#key ? unseal(this.#key, name, data) : data
  }
  assertWritable() {
    if (this.readOnly || this.#busy || existsSync(join(this.root, journal))) throw inconsistent()
  }
  write(name: string, raw: Buffer) {
    this.assertWritable()
    atomic(this.path(name), this.#key ? seal(this.#key, name, raw) : raw)
  }
  // Unique, unpublished IDs. The recording only references a file once the
  // write has completed. Do not block the capture pipe on a large disk flush.
  async writeAttachment(name: string, raw: Buffer) {
    this.assertWritable()
    this.#pendingWrites++
    const path = this.path(name)
    try {
      await writeFile(path, this.#key ? seal(this.#key, name, raw) : raw, {
        flag: 'wx',
        mode: 0o600,
        flush: true,
      })
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'EEXIST') await unlink(path).catch(() => {})
      throw error
    } finally {
      this.#pendingWrites--
    }
  }
  async setEncryption(enabled: boolean, password?: string) {
    this.assertWritable()
    if (this.#pendingWrites) throw inconsistent()
    if (this.mode === (enabled ? 'system' : 'plain')) return
    this.#busy = true
    try {
      if (enabled) {
        const key = this.#key ?? (password ? Buffer.from(password, 'base64url') : randomBytes(32))
        if (key.length !== 32 || (password && key.toString('base64url') !== password))
          throw new PasswordError()
        const envelope = await protect(key, this.safe)
        if (this.#key && this.testProfile) {
          await this.rememberUnlock()
          if (this.mode !== 'system') throw new KeyStoreUnavailable()
          return
        }
        if (this.#key) {
          // Rebind after manual recovery. Keep the existing key and all recording files.
          atomic(join(this.root, 'master.key'), envelope)
          this.mode = 'system'
        } else await this.convert({ key, envelope })
      } else {
        if (this.mode === 'recovered' && !existsSync(join(this.root, 'master.key')))
          throw new KeyStoreUnavailable()
        await this.convert()
      }
      await this.rememberUnlock()
    } finally {
      this.#busy = false
    }
  }
  private async convert(target?: { key: Buffer; envelope: Buffer }) {
    const names = files(this.root, this.encrypted, true, this.#key)
    if (!target) {
      for (const name of names.filter(managedMarkdown)) {
        const folder = join(this.root, 'Objects', name.split('/')[1])
        if (!existsSync(folder)) mkdirSync(folder, { mode: 0o700 })
        if (!lstatSync(folder).isDirectory()) throw inconsistent()
        if (existsSync(pathFor(this.root, name, false))) throw inconsistent()
      }
    }
    const path = join(this.root, 'master.key')
    atomic(join(this.root, journal), Buffer.from(JSON.stringify(names)))
    try {
      let lastYield = performance.now()
      for (const name of names) {
        if (transcript(name)) continue
        const raw = this.read(name)
        const dest = pathFor(this.root, name, !!target)
        const data = target ? seal(target.key, name, raw) : raw
        writeFileSync(dest, data, { mode: 0o600, flag: 'wx', flush: true })
        const saved = readFileSync(dest)
        if (!(target ? unseal(target.key, name, saved) : saved).equals(raw)) throw inconsistent()
        if (performance.now() - lastYield > 16) {
          await setImmediate()
          lastYield = performance.now()
        }
      }
      if (target) atomic(path, target.envelope)
      else unlinkSync(path)
      this.#key?.fill(0)
      this.#key = target?.key
      this.#sharedPassword = undefined
      this.mode = target ? 'system' : 'plain'
      if (!target && existsSync(join(this.root, recoveryFile)))
        unlinkSync(join(this.root, recoveryFile))
    } finally {
      recover(this.root, this.encrypted)
    }
  }
}
