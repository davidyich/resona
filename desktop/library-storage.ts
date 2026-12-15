import {
  createCipheriv,
  createDecipheriv,
  createHash,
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
async function systemKey(safe: Keychain, data: Buffer, path: string) {
  let value
  try {
    if (!(await safe.isAsyncEncryptionAvailable())) throw new KeyStoreUnavailable()
    value = await safe.decryptStringAsync(data)
  } catch {
    throw new KeyStoreUnavailable()
  }
  const key = Buffer.from(value.result, 'base64')
  if (key.length !== 32) throw new KeyStoreUnavailable()
  if (value.shouldReEncrypt) atomic(path, await protect(key, safe))
  return key
}

// A recovery password is a lossless, URL-safe encoding of the random 256-bit key.
// Authenticate an existing record before allowing any repair, cleanup or writes.
function recoveryKey(root: string, password: string) {
  if (typeof password !== 'string' || !/^[a-zA-Z0-9_-]{43}$/.test(password)) throw new PasswordError()
  const key = Buffer.from(password, 'base64url')
  if (key.toString('base64url') !== password) throw new PasswordError()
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
  static async open(root: string, safe: Keychain, password?: string) {
    mkdirSync(root, { recursive: true, mode: 0o700 })
    const path = join(root, 'master.key')
    const data = existsSync(path) ? readFileSync(path) : undefined
    const legacyLocal = data && starts(data, localPrefix)
    let key: Buffer | undefined
    let mode: LibraryProtection = 'plain'
    if (password !== undefined) {
      key = recoveryKey(root, password)
      mode = 'recovered'
    } else if (data) {
      if (legacyLocal) {
        key = data.subarray(localPrefix.length)
        if (key.length !== 32) throw inconsistent()
      } else {
        mode = 'system'
        key = await systemKey(safe, data, path)
      }
    }
    recover(root, !!key)
    const storage = new LibraryStorage(root, mode, safe, key)
    if (legacyLocal) await storage.convert()
    return storage
  }
  recoveryPassword() {
    if (!this.#key) throw inconsistent()
    return this.#key.toString('base64url')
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
    const data = readFileSync(this.path(name))
    return this.#key ? unseal(this.#key, name, data) : data
  }
  assertWritable() {
    if (this.#busy || existsSync(join(this.root, journal))) throw inconsistent()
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
      this.mode = target ? 'system' : 'plain'
    } finally {
      recover(this.root, this.encrypted)
    }
  }
}
