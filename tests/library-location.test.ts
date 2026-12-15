import { test, type TestContext } from 'node:test'
import assert from 'node:assert/strict'
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { entry } from '../desktop/domain'
import { Vault } from '../desktop/vault'
import {
  libraryLocation,
  libraryDestination,
  moveLibraryFiles,
  rememberLibrary,
  eraseLibraryFiles,
} from '../desktop/library-location'

const keychain = {
  isAsyncEncryptionAvailable: async () => true,
  encryptStringAsync: async (value: string) => Buffer.from(value).reverse(),
  decryptStringAsync: async (data: Buffer) => ({
    result: Buffer.from(data).reverse().toString(),
    shouldReEncrypt: false,
  }),
}
function fixture(t: TestContext) {
  const base = realpathSync(mkdtempSync(join(tmpdir(), 'resona-location-')))
  t.after(() => rmSync(base, { recursive: true, force: true }))
  const profile = join(base, 'profile'),
    documents = join(base, 'Documents'),
    selected = join(base, 'Сессии'),
    app = join(base, 'Resona.app')
  for (const path of [profile, documents, selected, app]) mkdirSync(path)
  return { profile, documents, selected, app }
}

test('New libraries use Documents without adopting unrelated folders or moving old profiles', (t) => {
  const { profile, documents } = fixture(t)
  const legacy = join(profile, 'vault'),
    folder = join(documents, 'Resona')
  assert.equal(libraryLocation(profile), legacy)
  assert.equal(libraryLocation(profile, documents), folder)
  mkdirSync(folder)
  writeFileSync(join(folder, 'private.txt'), 'unrelated')
  assert.equal(libraryLocation(profile, documents), join(documents, 'Resona (2)'))
  mkdirSync(legacy)
  writeFileSync(join(legacy, 'settings.json'), '{}')
  assert.equal(libraryLocation(profile, documents), legacy)
  rememberLibrary(profile, legacy)
  renameSync(legacy, legacy + '-unmounted')
  assert.throws(() => libraryLocation(profile, documents))
  mkdirSync(legacy)
  assert.throws(() => libraryLocation(profile, documents))
})

for (const encrypted of [true, false])
  test('Move, restart and erase only managed files, encrypted=' + encrypted, async (t) => {
    const { profile, documents, selected, app } = fixture(t)
    const root = libraryLocation(profile, documents)
    const vault = await Vault.open(root, keychain)
    vault.settings({ ...vault.prefs, onboarded: true })
    const note = vault.put({
      ...entry('meeting', 'Беседа', 'Источник'),
      status: 'ready',
      notes: 'Message',
    })
    const sound = 'mic-000000.flac'
    vault.audio(note.id, sound, Buffer.from('data'))
    if (encrypted) await vault.setEncryption(true)
    rememberLibrary(profile, root)
    writeFileSync(join(root, 'personal.md'), 'stay')
    writeFileSync(join(root, note.id, 'photo.png'), 'picture')
    writeFileSync(join(selected, 'other.txt'), 'stay')
    const target = libraryDestination(selected, root, profile, app)
    assert.equal(target, join(selected, 'Resona'))
    const files = vault.managedFiles()
    const original = files.map((name) => readFileSync(join(root, name)))
    await vault.relocate(async (inventory) => {
      assert.equal(await moveLibraryFiles(profile, root, target, app, inventory), true)
      return target
    })
    assert.equal(vault.root, target)
    assert.equal(libraryLocation(profile, documents), target)
    for (const [index, name] of files.entries()) {
      assert(!existsSync(join(root, name)))
      assert.deepEqual(readFileSync(join(target, name)), original[index])
    }
    assert.equal(readFileSync(join(root, note.id, 'photo.png'), 'utf8'), 'picture')
    assert.equal(readFileSync(join(root, 'personal.md'), 'utf8'), 'stay')
    vault.update(note.id, { notes: 'After move' })
    const rebound = await Vault.open(libraryLocation(profile, documents), keychain)
    assert.equal(rebound.get(note.id).notes, 'After move')
    assert.equal(rebound.audio(note.id, sound).toString(), 'data')
    assert.equal(existsSync(join(target, note.id, 'transcript.txt')), !encrypted)
    writeFileSync(join(target, 'own.txt'), 'untouched')
    await rebound.erase(async (names) => eraseLibraryFiles(profile, target, names))
    assert.deepEqual(readdirSync(target), ['own.txt'])
    assert(!existsSync(join(profile, 'library-location.json')))
    assert.equal(readFileSync(join(selected, 'other.txt'), 'utf8'), 'stay')
  })

test('Move refuses overlapping or changed destinations and never follows a link', async (t) => {
  const { profile, documents, selected, app } = fixture(t)
  const root = libraryLocation(profile, documents)
  const vault = await Vault.open(root, keychain)
  vault.settings({ ...vault.prefs, onboarded: true })
  rememberLibrary(profile, root)
  for (const folder of [root, profile, app])
    assert.throws(() => libraryDestination(folder, root, profile, app))
  const target = libraryDestination(selected, root, profile, app)
  writeFileSync(join(target, 'settings.json'), 'other')
  await assert.rejects(moveLibraryFiles(profile, root, target, app, vault.managedFiles()))
  assert.equal(readFileSync(join(target, 'settings.json'), 'utf8'), 'other')
  assert.equal(libraryLocation(profile, documents), root)
  assert(existsSync(join(root, 'settings.json')))
  symlinkSync(selected, join(documents, 'link'), 'junction')
  assert.throws(() => libraryDestination(join(documents, 'link'), root, profile, app))
  assert.throws(() => eraseLibraryFiles(profile, root, ['../other']))
  assert(existsSync(join(root, 'settings.json')))
})
