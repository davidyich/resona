import { test, type TestContext } from 'node:test'
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import {
  mkdirSync,
  mkdtempSync,
  realpathSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
  statSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { entry } from '../desktop/domain'
import { publicSettings } from '../desktop/provider-settings'
import { Vault, PasswordError } from '../desktop/vault'
import { rememberLibrary, libraryLocation } from '../desktop/library-location'
import { originalLibrary, selectLibrary, selectedLibrary } from '../desktop/test-workspace'

const safe = {
  isAsyncEncryptionAvailable: async () => true,
  encryptStringAsync: async (v: string) => Buffer.from(v).reverse(),
  decryptStringAsync: async (data: Buffer) => ({
    result: Buffer.from(data).reverse().toString(),
    shouldReEncrypt: true,
  }),
}
function setup(t: TestContext) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'resona-workspaces-')))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const original = join(root, 'Resona'),
    profile = join(root, 'Resona Test'),
    folder = join(root, 'Перенесённая папка')
  for (const path of [original, profile, folder]) mkdirSync(path)
  return { original, profile, folder }
}
function snapshot(root: string) {
  return readdirSync(root, { recursive: true, encoding: 'utf8' })
    .sort()
    .map((name) => {
      const f = join(root, name),
        info = statSync(f)
      return [name, info.ino, info.mtimeMs, info.isFile() ? readFileSync(f) : null]
    })
}
for (const encrypted of [true, false])
  test(
    'Read original library with isolated edits and credentials, encrypted=' + encrypted,
    async (t) => {
      const { original, profile, folder } = setup(t)
      const primary = await Vault.open(folder, safe)
      rememberLibrary(original, folder)
      primary.settings({
        ...primary.prefs,
        theme: 'dark',
        analysisPrompt: 'Use custom instructions',
        meeting: 'gigaam4',
        listen: true,
        meetingKeys: { start: 'Control+Shift+F6', pause: '', stop: '' },
        repo: 'example/private',
        keys: {
          openai: 'secret',
          deepseek: 'secret',
          polza: 'secret',
          openrouter: 'secret',
          token: 'secret',
          passphrase: 'secret',
        },
        cliEnabled: true,
        autoSync: true,
      })
      const active = primary.put(entry('meeting', 'Live', ''))
      const item = primary.put(entry('meeting', 'Original', ''))
      const data = Buffer.from('source audio')
      const track = { channel: 'mic' as const, start: 0, samples: 10, name: 'mic-000000.flac' }
      primary.audio(item.id, track.name, data)
      const file = { id: randomUUID(), name: 'brief.txt', mime: 'text/plain', size: 4 }
      await primary.addAttachment(item.id, file.id, Buffer.from('test'))
      primary.update(item.id, {
        status: 'ready',
        tracks: [track],
        objects: [{ type: 'file', id: 'file', at: 0, title: file.name, file }],
      })
      if (encrypted) await primary.setEncryption(true)
      const standalone = await Vault.open(join(profile, 'vault'), safe)
      standalone.settings({ ...standalone.prefs, theme: 'system' })
      rememberLibrary(profile, standalone.root)
      const before = snapshot(folder)
      selectLibrary(profile, original, true)
      const source = selectedLibrary(profile, original)!
      const overlay = await Vault.preview(source, profile, safe)
      assert.equal(overlay.prefs.theme, 'dark')
      assert.equal(overlay.prefs.meeting, 'gigaam4')
      assert.equal(overlay.prefs.listen, true)
      assert.equal(overlay.prefs.meetingKeys.start, primary.prefs.meetingKeys.start)
      assert.equal(overlay.prefs.analysisPrompt, 'Use custom instructions')
      assert(!overlay.prefs.repo && !overlay.prefs.cliEnabled && !overlay.prefs.autoSync)
      assert.deepEqual(overlay.prefs.keys, {
        openai: 'secret',
        deepseek: 'secret',
        polza: 'secret',
        openrouter: 'secret',
        token: '',
        passphrase: '',
      })
      assert.throws(() => overlay.store(), /Sync is unavailable/)
      assert.equal(overlay.all().length, 1)
      assert.throws(() => overlay.get(active.id))
      assert(overlay.available(item.id))
      assert.deepEqual(overlay.audio(item.id, track.name), data)
      assert.equal(overlay.attachment(item.id, file.id)?.toString(), 'test')
      assert.throws(() => overlay.audio(item.id, track.name, Buffer.from('bad')))
      overlay.update(item.id, { notes: 'Trial edit', objects: [] })
      overlay.settings({
        ...overlay.prefs,
        accent: 'orange',
        repo: 'example/private',
        autoSync: true,
        keys: { ...overlay.prefs.keys, token: 'github-credential' },
      })
      assert.equal(overlay.prefs.repo, '')
      assert.equal(overlay.prefs.keys.token, '')
      assert.equal(overlay.prefs.autoSync, false)
      assert(!JSON.stringify(publicSettings(overlay.prefs)).includes('secret'))
      const edited = await Vault.preview(source, profile, safe)
      assert.equal(edited.get(item.id).notes, 'Trial edit')
      assert.equal(edited.prefs.accent, 'orange')
      assert(!JSON.stringify(snapshot(edited.root).map(([name]) => name)).includes('flac'))
      for (const file of readdirSync(edited.root)) {
        const path = join(edited.root, file)
        if (!statSync(path).isFile()) continue
        const raw = readFileSync(path)
        assert(!raw.includes('secret'))
        if (encrypted) {
          assert(file.endsWith('.box'))
          assert(!raw.includes('Trial edit'))
        }
      }
      if (encrypted) {
        await assert.rejects(Vault.preview(source, profile, safe, 'wrong'), PasswordError)
        assert.equal(
          (await Vault.preview(source, profile, safe, primary.recoveryPassword())).get(item.id).notes,
          'Trial edit',
        )
      }
      // Changing one provider must not copy or freeze the other inherited keys.
      edited.settings({
        ...edited.prefs,
        keys: { ...edited.prefs.keys, deepseek: 'local-only', openrouter: '' },
      })
      if (!encrypted) {
        const delta = JSON.parse(readFileSync(join(edited.root, 'settings.json'), 'utf8'))
        assert.deepEqual(delta.keys, { deepseek: 'local-only', openrouter: '' })
      }
      edited.remove(item.id)
      assert.equal((await Vault.preview(source, profile, safe)).all().length, 0)
      assert.deepEqual(snapshot(folder), before)
      assert.deepEqual(primary.audio(item.id, track.name), data)
      assert.equal(primary.get(active.id).status, 'recording')
      primary.update(item.id, { notes: 'Changed in original' })
      primary.settings({
        ...primary.prefs,
        theme: 'light',
        keys: { ...primary.prefs.keys, openai: 'rotated', polza: '', deepseek: 'replaced' },
      })
      const fresh = await Vault.preview(source, profile, safe)
      assert.equal(fresh.get(item.id).notes, 'Changed in original')
      assert.equal(fresh.prefs.theme, 'light')
      assert.equal(fresh.prefs.keys.openai, 'rotated')
      assert.equal(fresh.prefs.keys.polza, '')
      assert.equal(fresh.prefs.keys.deepseek, 'local-only')
      assert.equal(fresh.prefs.keys.openrouter, '')
      assert.equal(primary.prefs.keys.openrouter, 'secret')
      assert.equal(fresh.prefs.accent, 'orange')
      selectLibrary(profile, original, false)
      assert.equal(selectedLibrary(profile, original), undefined)
      assert.equal(libraryLocation(profile), standalone.root)
      const standaloneAgain = await Vault.open(standalone.root, safe)
      assert.equal(standaloneAgain.prefs.theme, 'system')
      assert(!standaloneAgain.prefs.keys.openai)
    },
  )
test('Missing, replaced and converting libraries are never adopted or repaired by the preview', async (t) => {
  const { original, profile, folder } = setup(t)
  assert.throws(() => selectLibrary(profile, original, true))
  assert.deepEqual(readdirSync(original), [])
  const primary = await Vault.open(folder, safe)
  primary.settings(primary.prefs)
  rememberLibrary(original, folder)
  selectLibrary(profile, original, true)
  const source = originalLibrary(original)
  writeFileSync(join(folder, '.resona-convert'), '[]')
  const before = snapshot(folder)
  await assert.rejects(Vault.preview(source, profile, safe))
  assert.deepEqual(snapshot(folder), before)
  writeFileSync(join(folder, '.resona-library'), randomUUID())
  rememberLibrary(original, folder)
  assert.throws(() => selectedLibrary(profile, original))
  selectLibrary(profile, original, false)
  assert.equal(selectedLibrary(profile, original), undefined)
})

test('Legacy test overrides do not blank the untouched provider keys', async (t) => {
  const { original, profile, folder } = setup(t)
  const primary = await Vault.open(folder, safe)
  primary.settings({ ...primary.prefs, keys: { ...primary.prefs.keys, openai: 'from-original' } })
  rememberLibrary(original, folder)
  const source = originalLibrary(original)
  const old = await Vault.preview(source, profile, safe)
  writeFileSync(
    join(old.root, 'settings.json'),
    JSON.stringify({
      keys: { openai: '', deepseek: 'from-test', polza: '', openrouter: '', token: '', passphrase: '' },
    }),
  )
  const refreshed = await Vault.preview(source, profile, safe)
  assert.equal(refreshed.prefs.keys.openai, 'from-original')
  assert.equal(refreshed.prefs.keys.deepseek, 'from-test')
})
