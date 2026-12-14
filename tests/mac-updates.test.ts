import { test } from 'node:test'
import assert from 'node:assert/strict'
import { EventEmitter } from 'node:events'
import { mkdir, mkdtemp, readdir, readFile, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { createHash } from 'node:crypto'
import { MacUpdates } from '../desktop/mac-updates'

const requirement =
  'identifier "run.devos.resona" and anchor apple generic and certificate leaf[subject.OU] = ABCDE12345'
const zip = Buffer.from('mock signed application zip')

test('A trusted Mac update stages only a checked identity through a file feed and explicitly restarts', async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'resona-native-update-test-'))
  t.after(() => rm(root, { force: true, recursive: true }))
  const app = join(root, 'Resona.app')
  await mkdir(app)
  let team = 'ABCDE12345'
  let notarized = true
  let adhoc = false
  let candidateVersion = '0.1.18'
  let nativeChecks = 0
  let restarts = 0
  let mounts = 0
  let requirementChecks = 0
  let feedUrl = ''
  let failNative = false
  let failAttach = false
  const sequence: string[] = []
  const native = Object.assign(new EventEmitter(), {
    setFeedURL(options: { url: string; serverType: string }) {
      assert.equal(options.serverType, 'json')
      assert.equal(new URL(options.url).protocol, 'file:')
      feedUrl = options.url
    },
    checkForUpdates() {
      sequence.push('native-check')
      nativeChecks++
      void (async () => {
        const feed = JSON.parse(await readFile(fileURLToPath(feedUrl), 'utf8'))
        assert.equal(feed.currentRelease, '0.1.18')
        const update = feed.releases[0].updateTo
        assert.equal(new URL(update.url).protocol, 'file:')
        assert.equal(update.size, zip.length)
        assert.equal(update.sha256, createHash('sha256').update(zip).digest('hex'))
        assert.deepEqual(await readFile(fileURLToPath(update.url)), zip)
        sequence.push('native-staged')
        native.emit(failNative ? 'error' : 'update-downloaded', Error('native staging refused'))
      })().catch((error) => native.emit('error', error))
    },
    quitAndInstall() {
      sequence.push('restart')
      restarts++
    },
  })
  const run = async (binary: string, args: string[]) => {
    const installed = args.at(-1)?.startsWith(app)
    if (binary.endsWith('/codesign')) {
      if (args.includes('-R')) {
        requirementChecks++
        assert.equal(args[args.indexOf('-R') + 1], '=' + requirement)
      }
      if (args.includes('--display'))
        return {
          stdout: '',
          stderr: [
            'Identifier=run.devos.resona',
            'TeamIdentifier=' + (installed ? 'ABCDE12345' : team),
            ...(adhoc
              ? ['Signature=adhoc']
              : ['Authority=Developer ID Application: Example', 'Authority=Apple Root CA']),
            'designated => ' + requirement,
          ].join('\n'),
        }
    } else if (binary.endsWith('/plutil')) {
      return {
        stdout:
          args[1] === 'CFBundleIdentifier'
            ? 'run.devos.resona'
            : installed
              ? '0.1.17'
              : candidateVersion,
        stderr: '',
      }
    } else if (binary.endsWith('/spctl')) {
      return {
        stdout: '',
        stderr: 'source=' + (notarized ? 'Notarized Developer ID' : 'Unnotarized Developer ID'),
      }
    } else if (binary.endsWith('/hdiutil') && args[0] === 'attach') {
      if (failAttach) throw Error('attach unavailable')
      assert.ok(args.includes('-readonly'))
      assert.ok(args.includes('-nobrowse'))
      assert.ok(!args.includes('-noverify'))
      mounts++
      await mkdir(join(args[args.indexOf('-mountpoint') + 1], 'Resona.app'))
    } else if (binary.endsWith('/ditto')) {
      assert.ok(args.includes('--keepParent'))
      await writeFile(args.at(-1)!, zip)
    } else if (binary.endsWith('/xattr')) {
      assert.equal(args[0], '-w')
      assert.equal(args[1], 'com.apple.quarantine')
    }
    return { stdout: '', stderr: '' }
  }
  const service = new MacUpdates(app, '0.1.17', root, native as never, run)
  assert.equal(await service.eligible(), true)
  let idleChecks = 0
  await service.install(
    join(root, 'checked.dmg'),
    '0.1.18',
    () => {
      idleChecks++
      sequence.push('idle')
    },
    async () => {
      sequence.push('drained')
    },
  )
  assert.equal(restarts, 1)
  assert.equal(idleChecks, 2)
  assert.equal(requirementChecks, 1)
  assert.deepEqual(sequence, ['idle', 'native-check', 'native-staged', 'idle', 'drained', 'restart'])
  assert.deepEqual(await readdir(root), ['Resona.app'])

  team = 'OTHER12345'
  await assert.rejects(
    service.install('unused.dmg', '0.1.18', () => {}),
    /identity/,
  )
  candidateVersion = '0.1.19'
  team = 'ABCDE12345'
  await assert.rejects(
    service.install('unused.dmg', '0.1.18', () => {}),
    /identity/,
  )
  candidateVersion = '0.1.18'
  notarized = false
  assert.equal(await service.eligible(), false)
  await assert.rejects(
    service.install('unused.dmg', '0.1.18', () => {}),
    /Gatekeeper/,
  )
  notarized = true
  adhoc = true
  assert.equal(await service.eligible(), false)
  await assert.rejects(
    service.install('unused.dmg', '0.1.18', () => {}),
    /Developer ID/,
  )
  adhoc = false
  await assert.rejects(
    service.install('unused.dmg', '0.1.17', () => {}),
    /upgrade/,
  )
  await assert.rejects(
    service.install('unused.dmg', '0.1.18', () => {
      throw Error('busy')
    }),
    /busy/,
  )
  assert.equal(nativeChecks, 1)
  assert.equal(restarts, 1)
  failNative = true
  await assert.rejects(
    service.install('unused.dmg', '0.1.18', () => {}),
    /native staging refused/,
  )
  assert.equal(restarts, 1)
  assert.equal(mounts, 5)
  assert.deepEqual(await readdir(root), ['Resona.app'])
  failAttach = true
  await assert.rejects(
    service.install('unused.dmg', '0.1.18', () => {}),
    /attach unavailable/,
  )
  assert.deepEqual(await readdir(root), ['Resona.app'])
})

test('A symlinked Mac installation stays on the manual update route', async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'resona-update-link-test-'))
  t.after(() => rm(root, { force: true, recursive: true }))
  await mkdir(join(root, 'target'))
  const app = join(root, 'Resona.app')
  await symlink(join(root, 'target'), app)
  const native = Object.assign(new EventEmitter(), {
    setFeedURL() {},
    checkForUpdates() {},
    quitAndInstall() {},
  })
  const service = new MacUpdates(app, '0.1.17', root, native as never, async () => {
    assert.fail('A symlink must be rejected before invoking system verification')
  })
  assert.equal(await service.eligible(), false)
})
