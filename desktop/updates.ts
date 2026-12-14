import { execFile } from 'node:child_process'
import { createHash } from 'node:crypto'
import { createReadStream, createWriteStream } from 'node:fs'
import { lstat, mkdtemp, rename, rm, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { promisify } from 'node:util'
import { pipeline } from 'node:stream/promises'
import type { UpdateState } from './domain'

const repo = 'davidyich/resona'
const endpoint = 'repos/' + repo + '/releases'
export const releasesUrl = 'https://github.com/' + repo + '/releases'
export type PlatformPackage = 'dmg' | 'exe' | 'zip'
type Package = { id: number; name: string; size: number; digest: string }
type Release = { version: string; preview: boolean; notes: string; asset?: Package }
type Issue = NonNullable<UpdateState['issue']>
class UpdateError extends Error {
  constructor(readonly issue: Issue) {
    super(issue)
  }
}

export function compareVersions(a: string, b: string) {
  // A local test build must still offer the corresponding public X.Y.Z release.
  const x = a.split('-')[0].split('.').map(Number)
  const y = b.split('-')[0].split('.').map(Number)
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2] || Number(b.includes('-')) - Number(a.includes('-'))
}

// The public channel publishes its test builds as prereleases, with ordinary vX.Y.Z tags.
// Only a matching name, GitHub asset ID, byte count and SHA-256 authorize a download.
export function latestRelease(data: unknown, platform: PlatformPackage): Release {
  if (!Array.isArray(data)) throw new UpdateError('network')
  let best: Release | undefined
  for (const item of data) {
    if (
      item?.draft !== false ||
      typeof item.tag_name !== 'string' ||
      !/^v(?:0|[1-9]\d{0,7})(?:\.(?:0|[1-9]\d{0,7})){2}$/.test(item.tag_name)
    )
      continue
    const version = item.tag_name.slice(1)
    if (best && compareVersions(version, best.version) <= 0) continue
    const name =
      platform === 'dmg'
        ? 'Resona-' + version + '-mac-arm64.dmg'
        : platform === 'exe'
          ? 'Resona-Setup-' + version + '-win-x64.exe'
          : 'Resona-' + version + '-win-x64.zip'
    const asset = Array.isArray(item.assets) && item.assets.find((a: Package) => a?.name === name)
    // Keep both translations until the renderer selects the current interface language.
    // GitHub limits a release body to 125,000 characters.
    const notes = typeof item.body === 'string' ? item.body.slice(0, 125000) : ''
    best = { version, preview: item.prerelease === true, notes }
    if (
      asset &&
      asset.state === 'uploaded' &&
      Number.isSafeInteger(asset.id) &&
      asset.id > 0 &&
      Number.isSafeInteger(asset.size) &&
      asset.size > 0 &&
      asset.size <= 1024 ** 3 &&
      typeof asset.digest === 'string' &&
      /^sha256:[a-f0-9]{64}$/.test(asset.digest)
    )
      best.asset = { id: asset.id, size: asset.size, digest: asset.digest, name }
  }
  if (!best) throw new UpdateError('package')
  return best
}

type Source = AsyncIterable<Uint8Array>
async function* github(signal: AbortSignal, id?: number): Source {
  const path = id ? endpoint + '/assets/' + id : endpoint + '?per_page=100'
  const accept = id ? 'application/octet-stream' : 'application/vnd.github+json'
  const options = { signal, redirect: 'manual' as const }
  let res = await fetch('https://api.github.com/' + path, {
    ...options,
    headers: { Accept: accept, 'User-Agent': 'Resona' },
  })
  if ([401, 403, 404].includes(res.status)) throw new UpdateError('access')
  if (id && res.status === 302) {
    const cdn = new URL(res.headers.get('location') ?? '')
    if (cdn.protocol !== 'https:' || !cdn.hostname.endsWith('.githubusercontent.com'))
      throw new UpdateError('package')
    res = await fetch(cdn, options)
  }
  if (res.status !== 200 || !res.body) throw new UpdateError('network')
  const reader = res.body.getReader()
  try {
    while (true) {
      const { value, done } = await reader.read()
      if (done) return
      yield value
    }
  } finally {
    await reader.cancel().catch(() => {})
  }
}
async function list(signal: AbortSignal) {
  const chunks: Uint8Array[] = []
  let size = 0
  for await (const chunk of github(signal)) {
    size += chunk.length
    if (size > 8 * 1024 ** 2) throw new UpdateError('package')
    chunks.push(chunk)
  }
  return JSON.parse(Buffer.concat(chunks).toString('utf8')) as unknown
}

async function* checked(source: Source, asset: Package, progress?: (n: number) => void) {
  const hash = createHash('sha256')
  let total = 0,
    last = -1
  for await (const block of source) {
    total += block.length
    if (total > asset.size) throw new UpdateError('checksum')
    hash.update(block)
    const next = Math.min(99, Math.floor((100 * total) / asset.size))
    if (last !== next) progress?.((last = next))
    yield block
  }
  if (total !== asset.size || 'sha256:' + hash.digest('hex') !== asset.digest)
    throw new UpdateError('checksum')
}

export async function savePackage(
  folder: string,
  asset: Package,
  source: Source,
  progress: (n: number) => void,
  signal: AbortSignal,
) {
  const dir = await mkdtemp(join(folder, 'Resona-'))
  const part = join(dir, 'download.part')
  const target = join(dir, asset.name)
  try {
    await pipeline(
      checked(source, asset, progress),
      createWriteStream(part, { flags: 'wx', mode: 0o600 }),
      { signal },
    )
    signal.throwIfAborted()
    // Preserve the OS's downloaded-file protections when handing a package to Finder/Explorer.
    if (process.platform === 'win32') {
      await writeFile(part + ':Zone.Identifier', '[ZoneTransfer]\r\nZoneId=3\r\n')
    } else if (process.platform === 'darwin') {
      const timestamp = Math.floor(Date.now() / 1000).toString(16)
      await promisify(execFile)('/usr/bin/xattr', [
        '-w',
        'com.apple.quarantine',
        '0081;' + timestamp + ';Resona;',
        part,
      ])
    }
    signal.throwIfAborted()
    await rename(part, target)
    return target
  } catch (error) {
    await rm(dir, { recursive: true, force: true }).catch(() => {})
    throw error
  }
}

export async function verifyPackage(file: string, asset: Package) {
  if (!(await lstat(file)).isFile()) throw new UpdateError('checksum')
  for await (const _ of checked(createReadStream(file), asset)) {
    /* hash the bytes again before opening */
  }
}

export class Updates {
  state: UpdateState
  private asset?: Package
  private file?: string
  private controller?: AbortController
  private task?: Promise<void>

  constructor(
    installed: string,
    private platform: PlatformPackage,
    private notify: (state: UpdateState) => void,
    private canInstall?: () => Promise<boolean>,
  ) {
    this.state = { installed, phase: 'idle' }
  }
  private set(patch: Partial<UpdateState> & Pick<UpdateState, 'phase'>) {
    this.state = { installed: this.state.installed, ...patch }
    this.notify(this.state)
  }
  cancel() {
    this.controller?.abort()
    return this.task
  }
  async forget() {
    if (this.state.phase === 'checking' || this.state.phase === 'downloading') await this.cancel()
    if (this.state.phase === 'available' || this.state.phase === 'error') this.set({ phase: 'idle' })
  }
  check() {
    if (this.task || this.state.phase === 'verifying' || this.state.phase === 'installing') return
    this.asset = undefined
    this.file = undefined
    this.set({ phase: 'checking' })
    return this.run(20000, async (signal) => {
      const release = latestRelease(await list(signal), this.platform)
      signal.throwIfAborted()
      if (compareVersions(release.version, this.state.installed) <= 0) {
        this.set({ phase: 'current', latest: release.version })
        return
      }
      this.asset = release.asset
      this.set({
        phase: 'available',
        latest: release.version,
        preview: release.preview,
        notes: release.notes,
        name: this.asset?.name,
        bytes: this.asset?.size,
        issue: this.asset ? undefined : 'package',
      })
    })
  }
  download(folder: string) {
    if (this.task || !this.asset || this.state.phase !== 'available') return
    const asset = this.asset
    this.set({ ...this.state, phase: 'downloading', percent: 0, issue: undefined })
    return this.run(15 * 60 * 1000, async (signal) => {
      this.file = await savePackage(
        folder,
        asset,
        github(signal, asset.id),
        (percent) => this.set({ ...this.state, phase: 'downloading', percent }),
        signal,
      )
      const installation = (await this.canInstall?.().catch(() => false)) ? 'restart' : 'manual'
      signal.throwIfAborted()
      this.set({ ...this.state, phase: 'ready', percent: 100, installation })
    })
  }
  private run(timeout: number, fn: (s: AbortSignal) => Promise<void>) {
    const controller = (this.controller = new AbortController())
    const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(timeout)])
    this.task = fn(signal)
      .catch((err) => {
        const issue = controller.signal.aborted
          ? undefined
          : err instanceof UpdateError
            ? err.issue
            : ['EACCES', 'EPERM', 'ENOENT', 'ENOSPC', 'EROFS'].includes(err?.code)
              ? 'disk'
              : 'network'
        if (this.asset && issue !== 'access')
          this.set({ ...this.state, phase: 'available', percent: undefined, issue })
        else {
          this.set({ phase: issue ? 'error' : 'idle', issue })
        }
      })
      .finally(() => {
        this.controller = undefined
        this.task = undefined
      })
    return this.task
  }
  async open(launch: (file: string) => Promise<void>) {
    if (this.state.phase !== 'ready' || !this.file || !this.asset) return
    this.set({ ...this.state, phase: 'verifying' })
    try {
      await verifyPackage(this.file, this.asset)
    } catch {
      this.set({ phase: 'error', issue: 'checksum' })
      this.file = undefined
      return
    }
    try {
      await launch(this.file)
    } finally {
      if ((this.state.phase as UpdateState['phase']) !== 'installing')
        this.set({ ...this.state, phase: 'ready' })
    }
  }
  installing() {
    this.set({ ...this.state, phase: 'installing' })
  }
  manual() {
    this.set({ ...this.state, phase: 'ready', installation: 'manual', issue: 'install' })
  }
}
