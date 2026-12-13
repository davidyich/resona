import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdtemp, readdir, rm, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { latestRelease, Updates } from '../desktop/updates'

const bytes = Buffer.from('test package')
const names = [
  'Resona-0.1.12-mac-arm64.dmg',
  'Resona-Setup-0.1.12-win-x64.exe',
  'Resona-0.1.12-win-x64.zip',
]
const assets = names.map((name, i) => ({
  name,
  id: 10 + i,
  size: bytes.length,
  state: 'uploaded',
  digest: 'sha256:' + createHash('sha256').update(bytes).digest('hex'),
}))
const release = { tag_name: 'v0.1.12', draft: false, prerelease: true, assets }

test('Public releases select the highest published numeric version and the exact platform package', () => {
  const feed = [
    { ...release, tag_name: 'v0.1.9' },
    { ...release, tag_name: 'v1.0.0', draft: true },
    release,
    { ...release, tag_name: 'v0.1.12/../../bad' },
  ]
  for (const [i, format] of (['dmg', 'exe', 'zip'] as const).entries()) {
    const found = latestRelease(feed, format)
    assert.equal(found.version, '0.1.12')
    assert.equal(found.asset?.name, names[i])
    assert.equal(found.preview, true)
  }
  assert.equal(
    latestRelease([{ ...release, assets: [{ ...assets[0], digest: null }] }], 'dmg').asset,
    undefined,
  )
})

test('Update stream drops damaged files and rechecks the verified bytes before handoff', async (t) => {
  const folder = await mkdtemp(join(tmpdir(), 'resona-update-'))
  t.after(() => rm(folder, { recursive: true, force: true }))
  let corrupt = true
  const api = 'https://api.github.com/repos/davidyich/resona/releases'
  const cdn = 'https://release-assets.githubusercontent.com/package'
  t.mock.method(globalThis, 'fetch', async (request: string | URL, init: RequestInit) => {
    const url = String(request)
    const headers = new Headers(init.headers)
    if (url === cdn) {
      assert.equal(headers.has('Authorization'), false)
      return new Response(corrupt ? 'bad' : bytes)
    }
    assert.equal(headers.has('Authorization'), false)
    if (url === api + '?per_page=100') return Response.json([release])
    assert.equal(url, api + '/assets/10')
    return Response.redirect(cdn, 302)
  })
  const service = new Updates('0.1.11', 'dmg', (state) => assert.ok(!('token' in state)))
  await service.check()
  await service.download(folder)
  assert.equal(service.state.issue, 'checksum')
  assert.deepEqual(await readdir(folder), [])
  corrupt = false
  await service.download(folder)
  assert.equal(service.state.phase, 'ready')
  let file = ''
  await service.open(async (p) => {
    file = p
  })
  assert.equal(file, join(folder, (await readdir(folder))[0], names[0]))
  await writeFile(file, 'tampered')
  await service.open(async () => {
    assert.fail('damaged package must not open')
  })
  assert.equal(service.state.issue, 'checksum')
  const newer = new Updates('0.1.13', 'zip', () => {})
  await newer.check()
  assert.equal(newer.state.phase, 'current')
})
