import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdtemp, readdir, rm, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { compareVersions, latestRelease, Updates } from '../desktop/updates'
import { releaseNotes } from '../desktop/release-notes'

const bytes = Buffer.from('test package')
test('a local test build only upgrades to the same or a newer release', () => {
  assert.ok(compareVersions('0.1.17', '0.1.18-beta.1') < 0)
  assert.ok(compareVersions('0.1.18', '0.1.18-beta.1') > 0)
  assert.ok(compareVersions('0.1.21-beta.10', '0.1.21-beta.2') > 0)
})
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

test('Release notes follow the interface language even when the first translation is long', () => {
  const english = ('- ' + 'English change. '.repeat(400)).trim()
  const russian = '- Изменения на русском.'
  const body =
    '# Resona 0.1.12\r\n\r\n## English\r\n\r\n' + english + '\r\n\r\n## Русский\r\n\r\n' + russian
  const found = latestRelease([{ ...release, body }], 'dmg')
  assert.equal(releaseNotes(found.notes, 'en'), english)
  assert.equal(releaseNotes(found.notes, 'ru'), russian)
  assert.equal(releaseNotes('## English\nOnly English', 'ru'), '')
  assert.equal(releaseNotes('# Resona 0.1.1\n\nLegacy notes', 'en'), 'Legacy notes')
  assert.equal(
    releaseNotes('## English\nText\n```md\n## Русский\n```\n## Русский\nПеревод', 'ru'),
    'Перевод',
  )
})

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
  await assert.rejects(
    service.open(async () => {
      throw Error('installer unavailable')
    }),
    /installer unavailable/,
  )
  assert.equal(service.state.phase, 'ready', 'a failed handoff keeps the checked package available')
  let releaseHandoff!: () => void
  const handoff = service.open(
    () =>
      new Promise<void>((resolve) => {
        releaseHandoff = resolve
      }),
  )
  await service.open(async () => {
    assert.fail('a second click must not launch another installer')
  })
  // Verification is asynchronous; wait only for the mocked handoff, never launch an app.
  while (!releaseHandoff) await new Promise((resolve) => setImmediate(resolve))
  releaseHandoff()
  await handoff
  await writeFile(file, 'tampered')
  await service.open(async () => {
    assert.fail('damaged package must not open')
  })
  assert.equal(service.state.issue, 'checksum')
  const newer = new Updates('0.1.13', 'zip', () => {})
  await newer.check()
  assert.equal(newer.state.phase, 'current')
})

test('a current build never shows the notes for an older public release', async (t) => {
  const body = '## English\n- **New feature**'
  t.mock.method(globalThis, 'fetch', async () => Response.json([{ ...release, body }]))
  const current = new Updates('0.1.12', 'dmg', () => {})
  const preview = new Updates('0.1.13-beta.1', 'dmg', () => {})
  await current.check()
  await preview.check()
  assert.equal(current.state.notes, body)
  assert.equal(preview.state.notes, undefined)
})
