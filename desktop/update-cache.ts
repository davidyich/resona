import {
  lstat,
  mkdir,
  mkdtemp,
  readdir,
  readFile,
  rename,
  rm,
  rmdir,
  writeFile,
} from 'node:fs/promises'
import { join } from 'node:path'
import { createHmac, randomBytes, timingSafeEqual } from 'node:crypto'

export type UpdateChannel = 'release' | 'test'
export function validUpdateVersion(version: unknown, channel: UpdateChannel) {
  if (typeof version !== 'string') return false
  return channel === 'test'
    ? /^(?:0|[1-9]\d{0,7})(?:\.(?:0|[1-9]\d{0,7})){2}-beta\.[1-9]\d{0,7}$/.test(version)
    : /^(?:0|[1-9]\d{0,7})(?:\.(?:0|[1-9]\d{0,7})){2}$/.test(version)
}
export type PlatformPackage = 'dmg' | 'exe' | 'zip'
export type UpdatePackage = { id: number; name: string; size: number; digest: string }
export type CachedRelease = {
  version: string
  preview: boolean
  notes: string
  asset: UpdatePackage
}
export type CacheEntry = CachedRelease & {
  directory: string
  file: string
  checkedAt: number
  complete: boolean
  platform: PlatformPackage
  authenticated: boolean
}
export type CacheProtection = {
  isEncryptionAvailable(): boolean
  encryptString(value: string): Buffer
  decryptString(value: Buffer): string
  getSelectedStorageBackend?(): string
}
export type UpdateCacheOptions = { root: string; protection?: CacheProtection }

const marker = 'resona-update-cache-v1'
const manifestName = 'package.json'
export const offlineCacheAge = 7 * 24 * 60 * 60 * 1000
const retention = 30 * 24 * 60 * 60 * 1000

export function packageName(
  version: string,
  platform: PlatformPackage,
  channel: UpdateChannel = 'release',
) {
  const name = channel === 'test' ? 'Resona-Test' : 'Resona'
  return platform === 'dmg'
    ? name + '-' + version + '-mac-arm64.dmg'
    : platform === 'exe'
      ? name + '-Setup-' + version + '-win-x64.exe'
      : name + '-' + version + '-win-x64.zip'
}

export function samePackage(a: UpdatePackage, b: UpdatePackage) {
  return a.id === b.id && a.name === b.name && a.size === b.size && a.digest === b.digest
}

function validManifest(data: any, channel: UpdateChannel) {
  return (
    data?.owner === marker &&
    validUpdateVersion(data.version, channel) &&
    (channel !== 'test' || data.preview === true) &&
    ['dmg', 'exe', 'zip'].includes(data.platform) &&
    typeof data.preview === 'boolean' &&
    typeof data.notes === 'string' &&
    data.notes.length <= 125000 &&
    typeof data.complete === 'boolean' &&
    Number.isSafeInteger(data.checkedAt) &&
    data.checkedAt > 0 &&
    data.checkedAt <= Date.now() + 60_000 &&
    data.asset?.name === packageName(data.version, data.platform, channel) &&
    Number.isSafeInteger(data.asset.id) &&
    data.asset.id > 0 &&
    Number.isSafeInteger(data.asset.size) &&
    data.asset.size > 0 &&
    data.asset.size <= 1024 ** 3 &&
    typeof data.asset.digest === 'string' &&
    /^sha256:[a-f0-9]{64}$/.test(data.asset.digest)
  )
}

// Only marked directories and their exact, known files belong to this cache. In particular,
// never infer ownership of old Downloads/Resona-* directories from their names alone.
export class UpdateCache {
  private secret?: Promise<string | undefined>
  constructor(
    readonly root: string,
    readonly platform: PlatformPackage,
    private protection?: CacheProtection,
    private channel: UpdateChannel = 'release',
  ) {}

  private key() {
    return (this.secret ??= (async () => {
      const protection = this.protection
      if (
        !protection?.isEncryptionAvailable() ||
        protection.getSelectedStorageBackend?.() === 'basic_text'
      )
        return
      try {
        await this.ensure()
        const path = join(this.root, 'authentication-key')
        let sealed: Buffer
        try {
          const stat = await lstat(path)
          if (!stat.isFile() || stat.size > 16384) return
          sealed = await readFile(path)
        } catch (error: any) {
          if (error.code !== 'ENOENT') return
          const key = randomBytes(32).toString('hex')
          sealed = protection.encryptString(key)
          await writeFile(path, sealed, { flag: 'wx', mode: 0o600 })
        }
        const key = protection.decryptString(sealed)
        return /^[a-f0-9]{64}$/.test(key) ? key : undefined
      } catch {
        // A locked/unavailable keychain allows online verification, never offline trust.
        return undefined
      }
    })())
  }

  private payload(entry: Omit<CacheEntry, 'directory' | 'file' | 'authenticated'>) {
    return {
      owner: marker,
      version: entry.version,
      preview: entry.preview,
      notes: entry.notes,
      asset: {
        id: entry.asset.id,
        name: entry.asset.name,
        size: entry.asset.size,
        digest: entry.asset.digest,
      },
      platform: entry.platform,
      checkedAt: entry.checkedAt,
      complete: entry.complete,
    }
  }

  private async ensure() {
    await mkdir(this.root, { recursive: true, mode: 0o700 })
    if (!(await lstat(this.root)).isDirectory()) throw Error('Invalid update cache directory')
  }

  async entries(): Promise<CacheEntry[]> {
    try {
      if (!(await lstat(this.root)).isDirectory()) return []
    } catch (error: any) {
      if (error.code === 'ENOENT') return []
      throw error
    }
    const entries: CacheEntry[] = []
    for (const dir of await readdir(this.root, { withFileTypes: true })) {
      if (!dir.isDirectory() || !/^package-[a-zA-Z0-9]{6}$/.test(dir.name)) continue
      const directory = join(this.root, dir.name)
      try {
        const path = join(directory, manifestName)
        const stat = await lstat(path)
        if (!stat.isFile() || stat.size > 1024 * 1024) continue
        const data = JSON.parse(await readFile(path, 'utf8'))
        if (!validManifest(data, this.channel)) continue
        const key = await this.key()
        const expected =
          key &&
          createHmac('sha256', key)
            .update(JSON.stringify(this.payload(data)))
            .digest('hex')
        const authenticated =
          !!expected &&
          typeof data.authentication === 'string' &&
          /^[a-f0-9]{64}$/.test(data.authentication) &&
          timingSafeEqual(Buffer.from(expected, 'hex'), Buffer.from(data.authentication, 'hex'))
        entries.push({ ...data, directory, file: join(directory, data.asset.name), authenticated })
      } catch {
        // Unknown, malformed and unmarked entries are never deleted automatically.
      }
    }
    return entries.sort((a, b) => b.checkedAt - a.checkedAt)
  }

  private async write(entry: CacheEntry) {
    const data = this.payload(entry)
    const key = await this.key()
    const authentication = key && createHmac('sha256', key).update(JSON.stringify(data)).digest('hex')
    const temp = join(entry.directory, manifestName + '.part')
    await rm(temp, { force: true })
    await writeFile(temp, JSON.stringify({ ...data, authentication }), { mode: 0o600, flag: 'wx' })
    await rename(temp, join(entry.directory, manifestName))
    entry.authenticated = !!authentication
  }

  async begin(release: CachedRelease, checkedAt = Date.now()) {
    await this.ensure()
    const directory = await mkdtemp(join(this.root, 'package-'))
    const entry: CacheEntry = {
      ...release,
      directory,
      file: join(directory, release.asset.name),
      platform: this.platform,
      checkedAt,
      complete: false,
      authenticated: false,
    }
    try {
      await this.write(entry)
      return entry
    } catch (error) {
      await rmdir(directory).catch(() => {})
      throw error
    }
  }

  async confirm(entry: CacheEntry, release?: CachedRelease) {
    const updated = {
      ...entry,
      ...release,
      checkedAt: release ? Date.now() : entry.checkedAt,
      complete: true,
    }
    await this.write(updated)
    return updated
  }

  async remove(entry: CacheEntry) {
    // Do not recurse: files added by a person, another app, or a future format survive.
    if (!(await lstat(entry.directory).catch(() => undefined))?.isDirectory()) return
    for (const name of ['download.part', entry.asset.name, manifestName + '.part', manifestName]) {
      const file = join(entry.directory, name)
      const stat = await lstat(file).catch(() => undefined)
      if (stat?.isFile() || stat?.isSymbolicLink()) await rm(file, { force: true })
    }
    await rmdir(entry.directory).catch(() => {})
  }

  async prune(installed: string, compare: (a: string, b: string) => number) {
    const retained: CacheEntry[] = []
    for (const entry of await this.entries()) {
      if (
        !entry.complete ||
        compare(entry.version, installed) <= 0 ||
        Date.now() - entry.checkedAt > retention
      ) {
        await this.remove(entry).catch(() => {})
      } else if (entry.platform === this.platform) retained.push(entry)
    }
    return retained
  }

  async clear() {
    if (!(await lstat(this.root).catch(() => undefined))?.isDirectory()) return
    for (const entry of await this.entries()) await this.remove(entry)
    const key = join(this.root, 'authentication-key')
    if ((await lstat(key).catch(() => undefined))?.isFile()) await rm(key, { force: true })
    this.secret = undefined
    await rmdir(this.root).catch(() => {})
  }
}
