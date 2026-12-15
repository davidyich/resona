import { test, type TestContext } from 'node:test'
import assert from 'node:assert/strict'
import { createCipheriv, createDecipheriv, createHash, randomBytes } from 'node:crypto'
import { lstat, mkdir, mkdtemp, readFile, readdir, rm, symlink, writeFile } from 'node:fs/promises'
import { basename, dirname, join } from 'node:path'
import { tmpdir } from 'node:os'
import { Updates } from '../desktop/updates'
import { UpdateCache, offlineCacheAge, type CacheProtection } from '../desktop/update-cache'

const bytes = Buffer.from('verified Windows installer')
const asset = {
  id: 22,
  name: 'Resona-Setup-0.1.20-win-x64.exe',
  size: bytes.length,
  digest: 'sha256:' + createHash('sha256').update(bytes).digest('hex'),
}
const release = {
  version: '0.1.20',
  preview: false,
  notes: '## English\nUpdate\n## Русский\nОбновление',
  asset,
}
const feed = [
  {
    tag_name: 'v' + release.version,
    draft: false,
    prerelease: false,
    body: release.notes,
    assets: [{ ...asset, state: 'uploaded' }],
  },
]
const api = 'https://api.github.com/repos/davidyich/resona/releases'

// Models an OS-protected key without touching the actual user's Keychain or profile.
function protection(): CacheProtection {
  const key = randomBytes(32)
  return {
    isEncryptionAvailable: () => true,
    encryptString(value) {
      const iv = randomBytes(12)
      const cipher = createCipheriv('aes-256-gcm', key, iv)
      const encrypted = Buffer.concat([cipher.update(value, 'utf8'), cipher.final()])
      return Buffer.concat([iv, cipher.getAuthTag(), encrypted])
    },
    decryptString(value) {
      const decipher = createDecipheriv('aes-256-gcm', key, value.subarray(0, 12))
      decipher.setAuthTag(value.subarray(12, 28))
      return Buffer.concat([decipher.update(value.subarray(28)), decipher.final()]).toString('utf8')
    },
  }
}
async function profile(t: TestContext, protectedCache = true) {
  const profile = await mkdtemp(join(tmpdir(), 'resona-update-profile-'))
  t.after(() => rm(profile, { recursive: true, force: true }))
  return { root: join(profile, 'updates'), protection: protectedCache ? protection() : undefined }
}
function network(t: TestContext) {
  const requests = { packages: 0, offline: false, denied: false, feed }
  t.mock.method(globalThis, 'fetch', async (request: string | URL) => {
    if (requests.offline) throw TypeError('offline')
    if (requests.denied) return new Response('', { status: 403 })
    const url = String(request)
    if (url === api + '?per_page=100') return Response.json(requests.feed)
    assert.equal(url, api + '/assets/' + asset.id)
    requests.packages++
    return new Response(bytes)
  })
  return requests
}
async function download(t: TestContext, protectedCache = true) {
  const options = await profile(t, protectedCache)
  const requests = network(t)
  const updates = new Updates('0.1.19', 'exe', () => {}, undefined, options)
  await updates.check()
  await updates.download()
  assert.equal(updates.state.phase, 'ready')
  return { options, requests, updates }
}

test('a verified private installer survives a closed installer and an offline app restart, then is removed after upgrade', async (t) => {
  const { options, requests, updates } = await download(t)
  let original = ''
  await updates.open(async (file) => {
    original = file
  })
  assert.equal(dirname(dirname(original)), options.root)
  assert.match(basename(dirname(original)), /^package-[a-zA-Z0-9]{6}$/)
  assert.equal(basename(original), asset.name)
  await assert.rejects(
    updates.open(async () => {
      throw Error('installer closed')
    }),
    /installer closed/,
  )
  requests.offline = true
  const restarted = new Updates('0.1.19', 'exe', () => {}, undefined, options)
  await restarted.restore()
  assert.equal(restarted.state.phase, 'ready')
  await restarted.open(async (file) => {
    assert.equal(file, original)
  })
  await restarted.check()
  assert.equal(restarted.state.phase, 'ready', 'safe signed cache survives a network failure')
  assert.equal(requests.packages, 1)
  const installed = new Updates('0.1.20', 'exe', () => {}, undefined, options)
  await installed.restore()
  assert.equal(installed.state.phase, 'idle')
  await assert.rejects(lstat(original), { code: 'ENOENT' })
  assert.deepEqual(await readdir(options.root), ['authentication-key'])
})

test('without protected storage startup stays local, and a live release check reuses the bytes without another download', async (t) => {
  const { options, requests } = await download(t, false)
  requests.offline = true
  const restarted = new Updates('0.1.19', 'exe', () => {}, undefined, options)
  await restarted.restore()
  assert.equal(restarted.state.phase, 'idle')
  await restarted.open(async () => assert.fail('an unsigned manifest cannot authorize opening'))
  await restarted.check()
  assert.equal(restarted.state.issue, 'network')
  requests.offline = false
  await restarted.check()
  assert.equal(restarted.state.phase, 'ready')
  assert.equal(requests.packages, 1)
})

test('changing both the installer and its manifest cannot forge offline authorization or bypass the live hash', async (t) => {
  const { options, requests } = await download(t)
  const cache = new UpdateCache(options.root, 'exe', options.protection)
  const [entry] = await cache.entries()
  const malicious = Buffer.from('malicious installer')
  await writeFile(entry.file, malicious)
  const manifest = join(entry.directory, 'package.json')
  const data = JSON.parse(await readFile(manifest, 'utf8'))
  data.asset.size = malicious.length
  data.asset.digest = 'sha256:' + createHash('sha256').update(malicious).digest('hex')
  await writeFile(manifest, JSON.stringify(data))
  requests.offline = true
  const restarted = new Updates('0.1.19', 'exe', () => {}, undefined, options)
  await restarted.restore()
  assert.equal(restarted.state.phase, 'idle')
  await restarted.open(async () => assert.fail('forged metadata must not launch'))
  requests.offline = false
  await restarted.check()
  assert.equal(restarted.state.phase, 'available')
  await assert.rejects(lstat(entry.file), { code: 'ENOENT' })
  await restarted.download()
  assert.equal(restarted.state.phase, 'ready')
  assert.equal(requests.packages, 2)
})

test('unchanged trusted metadata still cannot open bytes modified after download', async (t) => {
  const { options, updates } = await download(t)
  const cache = new UpdateCache(options.root, 'exe', options.protection)
  const [entry] = await cache.entries()
  await writeFile(entry.file, 'tampered')
  await updates.open(async () => assert.fail('changed bytes must not launch'))
  assert.equal(updates.state.issue, 'checksum')
  await assert.rejects(lstat(entry.file), { code: 'ENOENT' })
})

test('pruning removes only marked owned files, preserving foreign files, directories and symlink targets', async (t) => {
  const options = await profile(t)
  const cache = new UpdateCache(options.root, 'exe', options.protection)
  const partial = await cache.begin(release)
  await writeFile(join(partial.directory, 'download.part'), 'partial download')
  const foreign = join(partial.directory, 'my notes.txt')
  await writeFile(foreign, 'keep')
  const unknown = join(options.root, 'package-ABCDEF')
  await mkdir(unknown)
  await writeFile(join(unknown, asset.name), 'unmarked user file')
  const outside = join(options.root, '..', 'Downloads')
  await mkdir(outside)
  await writeFile(join(outside, 'important.exe'), 'keep')
  await symlink(outside, join(options.root, 'package-UVWXYZ'), 'junction')
  const updates = new Updates('0.1.19', 'exe', () => {}, undefined, options)
  await updates.restore()
  await assert.rejects(lstat(join(partial.directory, 'download.part')), { code: 'ENOENT' })
  assert.equal(await readFile(foreign, 'utf8'), 'keep')
  assert.equal(await readFile(join(unknown, asset.name), 'utf8'), 'unmarked user file')
  assert.equal(await readFile(join(outside, 'important.exe'), 'utf8'), 'keep')
  assert.equal(await updates.clearCache(), true)
  await assert.rejects(lstat(join(options.root, 'authentication-key')), { code: 'ENOENT' })
  assert.equal(await readFile(foreign, 'utf8'), 'keep')
  assert.equal(await readFile(join(unknown, asset.name), 'utf8'), 'unmarked user file')
})

test('signed metadata older than the offline window requires a live release check', async (t) => {
  const now = Date.now()
  const clock = t.mock.method(Date, 'now', () => now - offlineCacheAge - 1000)
  const { options, requests } = await download(t)
  clock.mock.restore()
  requests.offline = true
  const restarted = new Updates('0.1.19', 'exe', () => {}, undefined, options)
  await restarted.restore()
  assert.equal(restarted.state.phase, 'idle')
  requests.offline = false
  await restarted.check()
  assert.equal(restarted.state.phase, 'ready')
  assert.equal(requests.packages, 1)
})

test('a live missing package or access denial cannot use an offline cache as authorization', async (t) => {
  const { options, requests } = await download(t)
  requests.denied = true
  const restarted = new Updates('0.1.19', 'exe', () => {}, undefined, options)
  await restarted.check()
  assert.equal(restarted.state.issue, 'access')
  assert.equal(restarted.state.phase, 'error')
  requests.denied = false
  requests.feed = [{ ...feed[0], assets: [] }]
  await restarted.check()
  assert.equal(restarted.state.phase, 'available')
  assert.equal(restarted.state.issue, 'package')
  assert.deepEqual(await readdir(options.root), ['authentication-key'])
})

test('a cancelled stream removes its partial cache and clear refuses an installer handoff', async (t) => {
  const options = await profile(t)
  network(t)
  const updates = new Updates('0.1.19', 'exe', () => {}, undefined, options)
  await updates.check()
  let streaming!: () => void
  const started = new Promise<void>((resolve) => {
    streaming = resolve
  })
  t.mock.method(
    globalThis,
    'fetch',
    async () =>
      new Response(
        new ReadableStream({
          start(controller) {
            controller.enqueue(bytes.subarray(0, 1))
            streaming()
          },
        }),
      ),
  )
  const downloading = updates.download()
  await started
  await updates.cancel()
  await downloading
  assert.equal(updates.state.phase, 'available')
  assert.deepEqual(await readdir(options.root), ['authentication-key'])
  updates.installing()
  assert.equal(await updates.clearCache(), false)
})

test('a symlink substituted for the cache root cannot redirect reset or download into another directory', async (t) => {
  const options = await profile(t)
  const outside = join(options.root, '..', 'personal-files')
  await mkdir(outside)
  await writeFile(join(outside, 'authentication-key'), 'user file')
  await symlink(outside, options.root, 'junction')
  const cache = new UpdateCache(options.root, 'exe', options.protection)
  await cache.clear()
  await assert.rejects(cache.begin(release), /Invalid update cache directory/)
  assert.equal(await readFile(join(outside, 'authentication-key'), 'utf8'), 'user file')
  assert.deepEqual(await readdir(outside), ['authentication-key'])
})

test('an unprotected storage backend cannot authenticate metadata for offline startup', async (t) => {
  const { options } = await download(t)
  options.protection!.getSelectedStorageBackend = () => 'basic_text'
  const restarted = new Updates('0.1.19', 'exe', () => {}, undefined, options)
  await restarted.restore()
  assert.equal(restarted.state.phase, 'idle')
  await restarted.open(async () => assert.fail('an unprotected backend cannot authorize launch'))
})
