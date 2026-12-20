import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { existsSync } from 'node:fs'
import { lstat, mkdir, readFile, rename, rm, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import type { Keychain } from './library-storage'
import { t } from './i18n'

export const testRepo = 'davidyich/resona-work'
export type TestFeed = {
  token(): Promise<string | undefined>
  cli(signal: AbortSignal, id?: number): AsyncIterable<Uint8Array>
}

// Keep the update credential outside both libraries, including the preview.
// Never copy the GitHub CLI credential into the application or its renderer.
export class TestUpdateAccess implements TestFeed {
  private file: string
  private legacy: string
  private pending = Promise.resolve()
  constructor(
    profile: string,
    private safe: Keychain,
    private directory = profile,
  ) {
    this.file = join(directory, 'test-update-access')
    this.legacy = join(profile, 'test-update-access')
  }
  private get savedFile() {
    if (existsSync(this.file)) return this.file
    if (this.legacy !== this.file && existsSync(this.legacy)) return this.legacy
  }
  get saved() {
    return !!this.savedFile
  }
  private serialize<T>(operation: () => Promise<T>) {
    const result = this.pending.then(operation)
    this.pending = result.then(
      () => {},
      () => {},
    )
    return result
  }
  save(value: string) {
    return this.serialize(() => this.saveToken(value))
  }
  private async saveToken(value: string) {
    if (typeof value !== 'string' || !/^\S{1,1024}$/.test(value))
      throw Error(t('Проверьте токен GitHub.', 'Check your GitHub token.'))
    if (!(await this.safe.isAsyncEncryptionAvailable()))
      throw Error(t('Системное хранилище ключей недоступно.', 'System key storage is unavailable.'))
    const bytes = await this.safe.encryptStringAsync(value)
    await this.write(bytes)
  }
  private async write(bytes: Buffer) {
    await mkdir(this.directory, { recursive: true, mode: 0o700 })
    const temp = this.file + '.' + randomUUID()
    try {
      await writeFile(temp, bytes, { flag: 'wx', mode: 0o600, flush: true })
      await rename(temp, this.file)
      if (this.legacy !== this.file) await rm(this.legacy, { force: true })
    } finally {
      await rm(temp, { force: true })
    }
  }
  clear() {
    return this.serialize(async () => {
      if (this.legacy !== this.file) await rm(this.legacy, { force: true })
      await rm(this.file, { force: true })
    })
  }
  token() {
    return this.serialize(() => this.readToken())
  }
  private async readToken() {
    const file = this.savedFile
    if (!file) return
    const info = await lstat(file)
    if (!info.isFile() || info.size > 32768) throw Error('Invalid update credential')
    const bytes = await readFile(file)
    const { result } = await this.safe.decryptStringAsync(bytes)
    if (!result) throw Error('Empty update credential')
    if (file !== this.file) await this.write(bytes).catch(() => {})
    return result
  }
  async *cli(signal: AbortSignal, id?: number) {
    const paths =
      process.platform === 'win32'
        ? [process.env.ProgramFiles, process.env['ProgramFiles(x86)']]
            .filter(Boolean)
            .map((folder) => join(folder!, 'GitHub CLI', 'gh.exe'))
        : ['/opt/homebrew/bin/gh', '/usr/local/bin/gh', '/usr/bin/gh']
    const executable = paths.find((file) => existsSync(file))
    if (!executable) throw Error('GitHub CLI unavailable')
    signal.throwIfAborted()
    const endpoint = 'repos/' + testRepo + '/releases' + (id ? '/assets/' + id : '?per_page=100')
    const accept = id ? 'application/octet-stream' : 'application/vnd.github+json'
    const child = spawn(
      executable,
      ['api', '--hostname', 'github.com', '-H', 'Accept: ' + accept, endpoint],
      {
        env: { ...process.env, GH_PROMPT_DISABLED: '1', GH_NO_UPDATE_NOTIFIER: '1' },
        stdio: ['ignore', 'pipe', 'ignore'],
        windowsHide: true,
        signal,
      },
    )
    const exit = new Promise<boolean>((resolve) => {
      child.once('error', () => resolve(false))
      child.once('close', (code) => resolve(code === 0))
    })
    try {
      for await (const chunk of child.stdout) yield chunk as Buffer
      if (!(await exit)) throw Error('GitHub CLI request failed')
    } finally {
      if (child.exitCode === null && !child.killed) child.kill()
    }
  }
}
