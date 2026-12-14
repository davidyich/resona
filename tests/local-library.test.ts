import { randomBytes } from 'node:crypto'
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { KeyStoreUnavailable, PasswordError, Vault } from '../desktop/vault'
import { entry, type Topic } from '../desktop/domain'
import { LibraryIndex } from '../desktop/retrieval'
import { newSuggestions } from '../desktop/suggestions'

const keychain = {
  isAsyncEncryptionAvailable: async () => true,
  encryptStringAsync: async (key: string) => Buffer.from(key).reverse(),
  decryptStringAsync: async (wrapped: Buffer) => ({
    result: Buffer.from(wrapped).reverse().toString(),
    shouldReEncrypt: false,
  }),
}
test('Plain libraries have no key, system protection is opt-in and a generated password restores all data', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'resona-plain-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  let calls = 0
  const deny = async (): Promise<never> => {
    calls++
    throw Error('Denied')
  }
  const unavailable = {
    isAsyncEncryptionAvailable: deny,
    encryptStringAsync: deny,
    decryptStringAsync: deny,
  }
  const local = await Vault.open(root, unavailable)
  const note = local.put({
    ...entry('dictation', 'Private', ''),
    originalDictation: 'Original',
    status: 'ready',
    tracks: [{ channel: 'mic', start: 0, samples: 20, name: 'mic-000001.flac' }],
  })
  const audio = Buffer.from('fLaC sample data')
  const track = note.tracks[0].name
  local.audio(note.id, track, audio)
  const sync = local.store()
  await sync.writeState('sample/library', { revisions: { a: 'revision' } })
  local.completeDigest('daily', 'day one')
  local.settings({ ...local.prefs, keys: { ...local.prefs.keys, openai: 'test secret' } })
  const file = (name: string) => readFileSync(join(root, name))
  const paths = () => readdirSync(root, { recursive: true, encoding: 'utf8' })
  assert.equal(Vault.protection(root), 'plain')
  assert(!existsSync(join(root, 'master.key')))
  assert.equal(JSON.parse(file(note.id + '.json').toString()).title, note.title)
  assert.deepEqual(file(join(note.id, track)), audio)
  assert.deepEqual(await sync.listAudio(note.id), [track])
  const digest = await sync.audioDigest!(note.id, track)
  const opened = await Vault.open(root, unavailable)
  assert.equal(opened.get(note.id).originalDictation, 'Original')
  assert.equal(calls, 0)
  assert.throws(() => opened.recoveryPassword())
  await assert.rejects(opened.setEncryption(true), KeyStoreUnavailable)
  assert(!existsSync(join(root, 'master.key')))
  assert.equal(opened.libraryProtection, 'plain')
  const working = await Vault.open(root, keychain)
  const converting = working.setEncryption(true)
  assert.throws(() => working.update(note.id, { title: 'Concurrent' }))
  await converting
  const auth = working.recoveryPassword()
  assert.ok(/^[A-Za-z0-9_-]{43}$/.test(auth))
  assert.equal(Vault.protection(root), 'system')
  assert(!paths().some((p) => p.endsWith('.json') || p.endsWith('.flac')))
  assert.equal(paths().filter((p) => p.endsWith('.box')).length, 5)
  assert(!file(note.id + '.box').includes('Private'))
  assert(!file('settings.box').includes('test secret'))
  assert(!file(join(note.id, track + '.box')).includes(audio))
  const master = file('master.key')
  assert(!master.includes(auth))
  if (process.platform !== 'win32') assert.equal(statSync(join(root, 'master.key')).mode & 0o077, 0)
  const automatic = await Vault.open(root, keychain)
  assert.equal(automatic.get(note.id).title, 'Private')
  assert.equal(automatic.libraryProtection, 'system')
  assert.ok(automatic.recoveryPassword() === auth)
  await assert.rejects(Vault.open(root, unavailable), KeyStoreUnavailable)
  await assert.rejects(
    Vault.open(root, unavailable, randomBytes(32).toString('base64url')),
    PasswordError,
  )
  await assert.rejects(Vault.open(root, unavailable, 'wrong'), PasswordError)
  const unlocked = await Vault.open(root, unavailable, auth)
  assert.equal(unlocked.lastDigest('daily'), 'day one')
  assert.equal(unlocked.get(note.id).title, 'Private')
  assert.equal(unlocked.prefs.keys.openai, 'test secret')
  assert.equal(unlocked.available(note.id), true)
  assert.deepEqual(await unlocked.store().listAudio(note.id), [track])
  assert.equal(await unlocked.store().audioDigest!(note.id, track), digest)
  assert.equal(unlocked.libraryProtection, 'recovered')
  await assert.rejects(unlocked.setEncryption(true), KeyStoreUnavailable)
  assert.deepEqual(file('master.key'), master)
  rmSync(join(root, 'master.key'))
  await assert.rejects(Vault.open(root, keychain), KeyStoreUnavailable)
  const recovered = await Vault.open(root, keychain, auth)
  await recovered.setEncryption(true)
  assert.ok((await Vault.open(root, keychain)).recoveryPassword() === auth)
  await recovered.setEncryption(false)
  assert.throws(() => recovered.recoveryPassword())
  calls = 0
  assert(!paths().some((p) => p.endsWith('.box') || p.endsWith('.key')))
  const again = await Vault.open(root, unavailable)
  assert.equal(again.libraryProtection, 'plain')
  assert.deepEqual(again.audio(note.id, track), audio)
  assert.deepEqual(await again.store().readState('sample/library'), { revisions: { a: 'revision' } })
  assert.equal(again.lastDigest('daily'), 'day one')
  assert.equal(calls, 0)
})

test('Conversion recovery honors the committed key, rejects collisions and never discards damaged source files', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'resona-convert-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const local = await Vault.open(root, keychain)
  local.settings({ ...local.prefs, repo: 'sample/library' })
  const note = local.put({ ...entry('note', 'Original', ''), status: 'ready' })
  const write = (name: string, data: Buffer | string) => writeFileSync(join(root, name), data)
  const journal = () => write('.resona-convert', JSON.stringify(['settings', note.id]))
  write('settings.box', 'interrupted')
  await assert.rejects(Vault.open(root, keychain))
  assert.equal(readFileSync(join(root, 'settings.box'), 'utf8'), 'interrupted')
  journal()
  const restored = await Vault.open(root, keychain)
  assert(!existsSync(join(root, 'settings.box')))
  assert.equal(restored.get(note.id).title, 'Original')
  await restored.setEncryption(true)
  journal()
  write(note.id + '.json', 'partial')
  const locked = await Vault.open(root, keychain)
  assert(!existsSync(join(root, note.id + '.json')))
  assert.equal(locked.get(note.id).title, 'Original')
  const saved = readFileSync(join(root, 'settings.box'))
  write('settings.box', 'damaged')
  await assert.rejects(locked.setEncryption(false))
  assert(!readdirSync(root).some((n) => n.endsWith('.json')))
  assert.equal(Vault.protection(root), 'system')
  write('settings.box', saved)
  assert.equal((await Vault.open(root, keychain)).prefs.repo, 'sample/library')
})

test('A legacy OS library stays protected until changed; raw local-key previews migrate to plain', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'resona-legacy-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const key = randomBytes(32)
  const master = join(root, 'master.key')
  writeFileSync(master, await keychain.encryptStringAsync(key.toString('base64')))
  const legacy = await Vault.open(root, keychain)
  const note = legacy.put({ ...entry('note', 'Retained', ''), status: 'ready' })
  assert.equal(legacy.libraryProtection, 'system')
  assert.ok(legacy.recoveryPassword() === key.toString('base64url'))
  const passwordLibrary = await Vault.open(root, keychain, legacy.recoveryPassword())
  assert.equal(passwordLibrary.get(note.id).title, 'Retained')
  writeFileSync(master, Buffer.concat([Buffer.from('resona/local-key/1\0'), key]))
  const plain = await Vault.open(root, keychain)
  assert.equal(plain.get(note.id).title, 'Retained')
  assert(!existsSync(master))
  assert(existsSync(join(root, note.id + '.json')))
})

test('Aliases, linked Markdown copy lifecycle, and deleting a column shared by several tasks', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'resona-markdown-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const store = await Vault.open(root, keychain)
  const project: Topic = { id: 'a', title: 'Release', type: 'project', at: 0 }
  const term: Topic = {
    id: '../b',
    title: '../Q:1?',
    type: 'custom',
    customType: '../Phase',
    at: 1,
    description: 'First line\nSecond line',
    aliases: ['Фаза', 'Milestone'],
    related: ['a'],
  }
  const task: Topic = { id: 'c', title: 'Go', type: 'task', at: 0, status: 'review', inProgress: true }
  const source = store.put({
    ...entry('meeting', 'Planning', ''),
    status: 'ready',
    objects: [project, term, task, { ...task, id: 'd' }],
    suggestions: [{ ...term, id: 'never' }],
  })
  assert.ok(!readdirSync(root).includes('Objects'))
  store.settings({
    ...store.prefs,
    showObjects: true,
    markdownObjects: true,
    taskStatuses: [{ id: 'review', name: 'Review' }],
  })
  const folder = store.objectsFolder
  const files = () =>
    readdirSync(folder, { recursive: true, encoding: 'utf8' }).filter((f) => f.endsWith('.md'))
  assert.equal(files().length, 4)
  const customFile = files().find((name) => name.startsWith('custom-'))!
  const md = readFileSync(join(folder, customFile), 'utf8')
  assert.match(md, /aliases: \["Фаза","Milestone"\]/)
  assert.ok(md.includes('[[project/Release--resona-'))
  assert.ok(md.includes('First line\nSecond line'))
  assert.equal(new LibraryIndex().search(store.all(), store.prefs, 'Фаза')[0].objectId, term.id)
  assert.deepEqual(newSuggestions([{ ...term, title: 'Milestone' }], store.all(), store.prefs), [])
  store.settings({ ...store.prefs, taskStatuses: [] })
  const next = store.get(source.id)
  assert.deepEqual(
    next.objects.slice(2).map((topic) => topic.status),
    ['active', 'active'],
  )
  store.update(source.id, { objects: [{ ...term, type: 'term', title: 'Renamed' }] })
  assert.equal(files().length, 1)
  assert.ok(files()[0].startsWith('term'))
  writeFileSync(join(folder, 'term', 'personal.md'), 'personal')
  store.remove(source.id)
  assert.equal(files().length, 1)
  assert.equal(readFileSync(join(folder, 'term', 'personal.md'), 'utf8'), 'personal')
})
