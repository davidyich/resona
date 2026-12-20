import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtemp, readFile, rm } from 'node:fs/promises'
import { createHash } from 'node:crypto'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { latestRelease, Updates } from '../desktop/updates'
import { UpdateCache } from '../desktop/update-cache'
import { TestUpdateAccess, type TestFeed } from '../desktop/test-updates'

const version = '0.1.22-beta.10'
const bytes = Buffer.from('test package')
const names = [
  'Resona-Test-0.1.22-beta.10-mac-arm64.dmg',
  'Resona-Test-Setup-0.1.22-beta.10-win-x64.exe',
  'Resona-Test-0.1.22-beta.10-win-x64.zip',
]
const beta = {
  draft: false,
  prerelease: true,
  tag_name: 'v' + version,
  assets: names.map((name, i) => ({
    name,
    id: i + 100,
    size: bytes.length,
    state: 'uploaded',
    digest: 'sha256:' + createHash('sha256').update(bytes).digest('hex'),
  })),
}
const releases = [
  { ...beta, tag_name: 'v1.0.0' },
  { ...beta, tag_name: 'v0.1.22-beta.9' },
  { ...beta, tag_name: 'v0.1.22-beta.11', draft: true },
  { ...beta, tag_name: 'v0.1.22-beta.12', prerelease: false },
  { ...beta, tag_name: 'v0.1.22-beta.13/../../x' },
  beta,
]
test('test updates accept only published numbered betas and the exact channel package', () => {
  assert.equal(latestRelease(releases, 'dmg').version, '1.0.0')
  assert.throws(() => latestRelease([beta], 'dmg'))
  for (const [i, format] of (['dmg', 'exe', 'zip'] as const).entries()) {
    const release = latestRelease(releases, format, 'test')
    assert.equal(release.version, version)
    assert.equal(release.asset?.name, names[i])
  }
  const wrong = { ...beta.assets[0], name: names[0].replace('-Test', '') }
  assert.equal(latestRelease([{ ...beta, assets: [wrong] }], 'dmg', 'test').asset, undefined)
})
test('private releases use a separate credential, never authorize CDN requests or public cache reuse', async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'resona-test-feed-'))
  t.after(() => rm(root, { recursive: true, force: true }))
  const token = 'local-update-token'
  const access = new TestUpdateAccess(root, {
    isAsyncEncryptionAvailable: async () => true,
    encryptStringAsync: async (s) => Buffer.from(s).reverse(),
    decryptStringAsync: async (data) => ({
      result: Buffer.from(data).reverse().toString(),
      shouldReEncrypt: false,
    }),
  })
  assert.equal(await access.token(), undefined)
  await access.save(token)
  assert(!(await readFile(join(root, 'test-update-access'))).includes(token))
  const endpoint = 'https://api.github.com/repos/davidyich/resona-work/releases'
  const cdn = 'https://release-assets.githubusercontent.com/private'
  t.mock.method(globalThis, 'fetch', async (input: string | URL, init: RequestInit) => {
    const url = String(input),
      headers = new Headers(init.headers)
    assert.equal(init.redirect, 'manual')
    if (url === cdn) {
      assert.equal(headers.has('Authorization'), false)
      return new Response(bytes)
    }
    assert.equal(headers.get('Authorization'), 'Bearer ' + token)
    if (url === endpoint + '?per_page=100') return Response.json(releases)
    assert.equal(url, endpoint + '/assets/101')
    return Response.redirect(cdn, 302)
  })
  const s = new Updates(
    '0.1.22-beta.9',
    'exe',
    (state) => assert(!JSON.stringify(state).includes(token)),
    undefined,
    { root },
    access,
  )
  await s.check()
  assert.equal(s.state.phase, 'available')
  await s.download()
  assert.equal(s.state.phase, 'ready')
  const testEntries = await new UpdateCache(root, 'exe', undefined, 'test').entries()
  assert.equal(testEntries.length, 1)
  assert.equal((await new UpdateCache(root, 'exe').entries()).length, 0)
  assert(!(await readFile(join(testEntries[0].directory, 'package.json'))).includes(token))
  await access.clear()
  assert(!access.saved)
})
test('a CLI session can fetch the beta index and asset without an app token; a signed-out device requests access', async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'resona-cli-update-'))
  t.after(() => rm(root, { recursive: true, force: true }))
  const feed: TestFeed = {
    token: async () => undefined,
    async *cli(_, id) {
      if (id == null) yield Buffer.from(JSON.stringify(releases))
      else {
        assert.equal(id, 102)
        yield bytes
      }
    },
  }
  const service = new Updates('0.1.22-beta.3', 'zip', () => {}, undefined, { root }, feed)
  await service.check()
  await service.download()
  assert.equal(service.state.name, names[2])
  assert.equal(service.state.phase, 'ready')
  const denied = new Updates(
    version,
    'zip',
    () => {},
    undefined,
    { root },
    {
      ...feed,
      async *cli() {
        throw Error('sign-in required')
      },
    },
  )
  await denied.check()
  assert.equal(denied.state.issue, 'access')
})

test('moves the encrypted update token out of the installation profile and clears both locations explicitly', async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'resona-test-credential-migration-'))
  t.after(() => rm(root, { recursive: true, force: true }))
  const profile = join(root, 'profile')
  const durable = join(root, 'access')
  const safe = {
    isAsyncEncryptionAvailable: async () => true,
    encryptStringAsync: async (s: string) => Buffer.from(s).reverse(),
    decryptStringAsync: async (data: Buffer) => ({
      result: Buffer.from(data).reverse().toString(),
      shouldReEncrypt: false,
    }),
  }
  const token = 'sample-private-update-access'
  const legacy = new TestUpdateAccess(profile, safe)
  await legacy.save(token)
  const current = new TestUpdateAccess(profile, safe, durable)
  assert.equal(await current.token(), token)
  assert.equal(legacy.saved, false)
  assert(!(await readFile(join(durable, 'test-update-access'))).includes(token))
  await rm(profile, { recursive: true, force: true })
  const reinstalled = new TestUpdateAccess(profile, safe, durable)
  assert.equal(await reinstalled.token(), token)
  await reinstalled.save('sample-replacement')
  assert.equal(await current.token(), 'sample-replacement')
  await reinstalled.clear()
  assert.equal(await current.token(), undefined)
})
