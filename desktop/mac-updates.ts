import { execFile } from 'node:child_process'
import { createHash } from 'node:crypto'
import { constants, createReadStream } from 'node:fs'
import { access, lstat, mkdir, mkdtemp, realpath, rm, stat, writeFile } from 'node:fs/promises'
import { basename, dirname, join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { promisify } from 'node:util'
import type { AutoUpdater } from 'electron'
import { compareVersions } from './updates'

type Run = (binary: string, args: string[]) => Promise<{ stdout: string; stderr: string }>
const execute: Run = (binary, args) =>
  promisify(execFile)(binary, args, {
    timeout: 120000,
    maxBuffer: 2 * 1024 ** 2,
  })
type NativeUpdater = Pick<
  AutoUpdater,
  'on' | 'removeListener' | 'setFeedURL' | 'checkForUpdates' | 'quitAndInstall'
>
type Identity = { team: string; requirement: string; version: string }
const bundleId = 'run.devos.resona'

// Electron's own Squirrel.Mac performs the replacement and rollback. This adapter
// never writes to the installed bundle or changes quarantine, permissions or trust.
export class MacUpdates {
  constructor(
    private app: string,
    private version: string,
    private temp: string,
    private native: NativeUpdater,
    private run: Run = execute,
  ) {
    // Native errors may arrive after a timeout; never turn a failed update into a crash.
    this.native.on('error', () => {})
  }

  private async identity(app: string): Promise<Identity> {
    if (
      !(await lstat(app)).isDirectory() ||
      (await realpath(app)) !== join(await realpath(dirname(app)), basename(app))
    )
      throw Error('Unsupported application location')
    await this.run('/usr/bin/codesign', ['--verify', '--deep', '--strict', app])
    const signature = await this.run('/usr/bin/codesign', ['--display', '--verbose=4', '-r-', app])
    const details = signature.stderr + '\n' + signature.stdout
    const team = /^TeamIdentifier=([A-Z0-9]{10})$/m.exec(details)?.[1]
    const requirement = /^(?:# )?designated => (.+)$/m.exec(details)?.[1]
    if (
      !team ||
      !requirement ||
      !/^Authority=Developer ID Application: /m.test(details) ||
      !/^Authority=Apple Root CA$/m.test(details) ||
      !/^Identifier=run\.devos\.resona$/m.test(details)
    )
      throw Error('A trusted Developer ID signature is required')
    const plist = join(app, 'Contents', 'Info.plist')
    const read = async (key: string) =>
      (await this.run('/usr/bin/plutil', ['-extract', key, 'raw', '-o', '-', plist])).stdout.trim()
    if ((await read('CFBundleIdentifier')) !== bundleId) throw Error('Unexpected bundle identifier')
    const version = await read('CFBundleShortVersionString')
    if (!/^(?:0|[1-9]\d{0,7})(?:\.(?:0|[1-9]\d{0,7})){2}$/.test(version))
      throw Error('Unexpected bundle version')
    const assessment = await this.run('/usr/sbin/spctl', [
      '--assess',
      '--type',
      'execute',
      '--verbose=4',
      app,
    ])
    if (!/^source=Notarized Developer ID$/m.test(assessment.stderr + '\n' + assessment.stdout))
      throw Error('Gatekeeper must accept the notarized application')
    return { team, requirement, version }
  }

  private async installed() {
    if (basename(this.app) !== 'Resona.app') throw Error('Unsupported application name')
    await access(this.app, constants.W_OK)
    await access(dirname(this.app), constants.W_OK)
    const identity = await this.identity(this.app)
    if (identity.version !== this.version) throw Error('The installed version changed')
    return identity
  }

  async eligible() {
    try {
      await this.installed()
      return true
    } catch {
      return false
    }
  }

  async install(
    dmg: string,
    version: string,
    ensureIdle: () => void,
    prepareRestart?: () => Promise<void>,
  ) {
    const old = await this.installed()
    if (
      !/^(?:0|[1-9]\d{0,7})(?:\.(?:0|[1-9]\d{0,7})){2}$/.test(version) ||
      compareVersions(version, old.version) <= 0
    )
      throw Error('An upgrade is required')
    const stage = await mkdtemp(join(this.temp, 'resona-install-'))
    const mount = join(stage, 'image')
    let mounted = false
    try {
      await mkdir(mount)
      // hdiutil verifies the image; no -noverify, Finder or Apple Events.
      mounted = true
      await this.run('/usr/bin/hdiutil', [
        'attach',
        '-readonly',
        '-nobrowse',
        '-noautoopen',
        '-mountpoint',
        mount,
        dmg,
      ])
      const candidate = join(mount, 'Resona.app')
      const next = await this.identity(candidate)
      if (next.team !== old.team || next.version !== version) throw Error('Unexpected update identity')
      await this.run('/usr/bin/codesign', [
        '--verify',
        '--deep',
        '--strict',
        '-R',
        '=' + old.requirement,
        candidate,
      ])
      const zip = join(stage, 'Resona.zip')
      await this.run('/usr/bin/ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', candidate, zip])
      await this.run('/usr/bin/hdiutil', ['detach', mount])
      mounted = false
      // Preserve the downloaded-file boundary for the local native handoff too.
      await this.run('/usr/bin/xattr', [
        '-w',
        'com.apple.quarantine',
        '0081;' + Math.floor(Date.now() / 1000).toString(16) + ';Resona;',
        zip,
      ])
      const hash = createHash('sha256')
      for await (const chunk of createReadStream(zip)) hash.update(chunk)
      const feed = join(stage, 'releases.json')
      await writeFile(
        feed,
        JSON.stringify({
          currentRelease: version,
          releases: [
            {
              version,
              updateTo: {
                version,
                name: 'Resona ' + version,
                notes: '',
                url: pathToFileURL(zip).href,
                sha256: hash.digest('hex'),
                size: (await stat(zip)).size,
              },
            },
          ],
        }),
        { mode: 0o600, flag: 'wx' },
      )
      const current = await this.installed()
      if (current.team !== old.team || current.requirement !== old.requirement)
        throw Error('The installed identity changed during preparation')
      ensureIdle()
      await this.stageNative(feed)
      ensureIdle()
      await prepareRestart?.()
      // Only a user click reaches here. No startup hook, timer or launch agent.
      this.native.quitAndInstall()
    } finally {
      if (mounted) {
        try {
          await this.run('/usr/bin/hdiutil', ['detach', mount])
          mounted = false
        } catch {
          // A failed attach often leaves an ordinary empty directory. Remove it;
          // retain the stage only when a real device is still mounted there.
          try {
            mounted = (await stat(mount)).dev !== (await stat(stage)).dev
          } catch {
            /* leave an uncertain mount intact */
          }
        }
      }
      if (!mounted) await rm(stage, { recursive: true, force: true }).catch(() => {})
    }
  }

  private stageNative(feed: string) {
    return new Promise<void>((resolve, reject) => {
      const cleanup = () => {
        clearTimeout(timer)
        this.native.removeListener('error', failed)
        this.native.removeListener('update-not-available', unavailable)
        this.native.removeListener('update-downloaded', downloaded)
      }
      const failed = (error: Error) => {
        cleanup()
        reject(error)
      }
      const unavailable = () => failed(Error('The native updater declined this update'))
      const downloaded = () => {
        cleanup()
        resolve()
      }
      const timer = setTimeout(() => failed(Error('The native updater timed out')), 120000)
      this.native.on('error', failed)
      this.native.on('update-not-available', unavailable)
      this.native.on('update-downloaded', downloaded)
      try {
        // Both metadata and ZIP use file://. No listener or local network is opened.
        this.native.setFeedURL({ url: pathToFileURL(feed).href, serverType: 'json' })
        this.native.checkForUpdates()
      } catch (error) {
        failed(error instanceof Error ? error : Error(String(error)))
      }
    })
  }
}
