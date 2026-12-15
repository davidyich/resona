import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { entry } from '../desktop/domain'
import { Vault } from '../desktop/vault'
import { LibraryStorage } from '../desktop/library-storage'
import { readableTranscript } from '../desktop/readable-transcript'

const keychain = {
  isAsyncEncryptionAvailable: async () => true,
  encryptStringAsync: async (key: string) => Buffer.from(key).reverse(),
  decryptStringAsync: async (bytes: Buffer) => ({
    result: Buffer.from(bytes).reverse().toString(),
    shouldReEncrypt: false,
  }),
}
function profile(t: { after(fn: () => void): void }) {
  const root = mkdtempSync(join(tmpdir(), 'resona-readable-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  return root
}

test('Readable transcripts track saves, sync and old entries without rewriting unchanged text', async (t) => {
  const root = profile(t)
  const vault = await Vault.open(root, keychain)
  const note = vault.put({
    ...entry('meeting', 'Встреча 世界', 'Заметки\nстрока 2'),
    notes: 'Заметки\nстрока 2',
    status: 'ready',
    recordingNotes: 'Во время записи',
    segments: [{ channel: 'mic', start: 61900, end: 63000, text: 'Привет мир' }],
  })
  const path = join(root, note.id, 'transcript.txt')
  const content = readFileSync(path, 'utf8')
  assert.match(content, /Встреча 世界/)
  assert.match(content, /Заметки\nстрока 2/)
  assert.match(content, /Во время записи/)
  assert.match(content, /\[00:01:01\] Microphone: Привет мир/)
  const before = statSync(path).mtimeMs
  vault.update(note.id, { message: 'Status changed' })
  assert.equal(statSync(path).mtimeMs, before)
  await vault
    .store()
    .put({ ...vault.get(note.id), title: 'Synced title', updatedAt: note.updatedAt + 2 })
  assert.match(readFileSync(path, 'utf8'), /Synced title/)
  rmSync(path)
  await Vault.open(root, keychain)
  assert.match(readFileSync(path, 'utf8'), /Synced title/)
})

test('Transcript copies disappear atomically on encryption and are regenerated after decrypting', async (t) => {
  const root = profile(t)
  const vault = await Vault.open(root, keychain)
  const note = vault.put({ ...entry('note', 'Secret title', 'Secret notes'), status: 'ready' })
  const path = join(root, note.id, 'transcript.txt')
  await vault.setEncryption(true)
  assert.equal(existsSync(path), false)
  assert.equal(existsSync(path + '.box'), false)
  assert.equal(
    readdirSync(root, { recursive: true, encoding: 'utf8' }).filter((name) => name.endsWith('.box'))
      .length,
    1,
  )
  vault.update(note.id, { notes: 'Changed while protected' })
  const reopened = await Vault.open(root, keychain)
  assert.equal(existsSync(path), false)
  await reopened.setEncryption(false)
  assert.match(readFileSync(path, 'utf8'), /Changed while protected/)
})

test('Transcript conversion failure and interrupted cleanup honor the committed format', async (t) => {
  const root = profile(t)
  const vault = await Vault.open(root, keychain)
  const note = vault.put({ ...entry('note', 'Secret', ''), status: 'ready' })
  const relative = note.id + '/transcript.txt'
  const path = join(root, relative)
  const raw = readFileSync(path)
  writeFileSync(join(root, note.id + '.box'), 'collision')
  await assert.rejects(vault.setEncryption(true))
  assert.deepEqual(readFileSync(path), raw)
  assert.equal(existsSync(join(root, 'master.key')), false)
  assert.equal(readFileSync(join(root, note.id + '.box'), 'utf8'), 'collision')
  writeFileSync(join(root, '.resona-convert'), JSON.stringify([note.id, relative]))
  await Vault.open(root, keychain)
  assert.deepEqual(readFileSync(path), raw)
  assert.equal(existsSync(join(root, note.id + '.box')), false)
  await vault.setEncryption(true)
  writeFileSync(path, raw)
  writeFileSync(join(root, '.resona-convert'), JSON.stringify([note.id, relative]))
  await Vault.open(root, keychain)
  assert.equal(existsSync(path), false)
  assert.equal(existsSync(path + '.box'), false)
})

test('Personal files and links are neither managed nor overwritten, including record deletion', async (t) => {
  const root = profile(t)
  const vault = await Vault.open(root, keychain)
  const note = { ...entry('note', 'Collision', ''), status: 'ready' as const }
  mkdirSync(join(root, note.id))
  const path = join(root, note.id, 'transcript.txt')
  writeFileSync(path, 'personal transcript')
  writeFileSync(join(root, note.id, 'personal.txt'), 'personal file')
  vault.put(note)
  assert.equal(vault.transcriptError, true)
  assert.equal(readFileSync(path, 'utf8'), 'personal transcript')
  assert.deepEqual(vault.managedFiles(), [note.id + '.json'])
  vault.remove(note.id)
  assert.equal(readFileSync(path, 'utf8'), 'personal transcript')
  assert.equal(readFileSync(join(root, note.id, 'personal.txt'), 'utf8'), 'personal file')
  if (process.platform !== 'win32') {
    const linked = { ...entry('note', 'Linked', ''), status: 'ready' as const }
    mkdirSync(join(root, linked.id))
    const target = join(root, 'personal-target.txt')
    writeFileSync(target, readableTranscript(linked))
    symlinkSync(target, join(root, linked.id, 'transcript.txt'))
    vault.put(linked)
    assert.equal(vault.managedFiles().includes(linked.id + '/transcript.txt'), false)
    vault.remove(linked.id)
    assert.equal(existsSync(target), true)
  }
})

test('Managed files enumerate real plain and encrypted paths while rejecting typed symlinks', async (t) => {
  const root = profile(t)
  const vault = await Vault.open(root, keychain)
  const note = vault.put({
    ...entry('note', 'Managed', ''),
    status: 'ready',
    objects: [{ id: 'term', title: 'Term', type: 'term', at: 0 }],
  })
  vault.settings(vault.prefs)
  vault.audio(note.id, 'mic-000001.flac', Buffer.from('audio'))
  writeFileSync(join(root, 'personal.txt'), 'personal')
  const paths = vault.managedFiles()
  assert.ok(paths.includes(note.id + '.json'))
  assert.ok(paths.includes(note.id + '/transcript.txt'))
  assert.ok(paths.includes(note.id + '/mic-000001.flac'))
  assert.ok(paths.some((name) => name.startsWith('Objects/term/') && name.endsWith('.md')))
  assert.ok(!paths.includes('personal.txt'))
  await vault.setEncryption(true)
  const encrypted = vault.managedFiles()
  assert.ok(encrypted.includes('master.key'))
  assert.ok(encrypted.includes(note.id + '.box'))
  assert.ok(encrypted.includes(note.id + '/mic-000001.flac.box'))
  assert.ok(encrypted.some((name) => /^Objects\/resona-[a-f0-9]{64}\.box$/.test(name)))
  assert.ok(!encrypted.some((name) => name.includes('transcript')))
  if (process.platform !== 'win32') {
    rmSync(join(root, note.id, 'mic-000001.flac.box'))
    symlinkSync(join(root, 'personal.txt'), join(root, note.id, 'mic-000001.flac.box'))
    assert.throws(() => vault.managedFiles())
  }
})

test('Relocation locks writes, updates all paths, and erase remains locked after success', async (t) => {
  const outer = profile(t)
  const root = join(outer, 'source')
  const destination = join(outer, 'destination')
  const vault = await Vault.open(root, keychain)
  const note = vault.put({ ...entry('note', 'Move', ''), status: 'ready' })
  let release!: () => void
  const blocked = new Promise<void>((resolve) => {
    release = resolve
  })
  const moving = vault.relocate(async (files) => {
    assert.ok(files.includes(note.id + '/transcript.txt'))
    await blocked
    renameSync(root, destination)
    return destination
  })
  assert.throws(() => vault.update(note.id, { title: 'Blocked' }))
  assert.throws(() => vault.audio(note.id, 'mic-000001.flac', Buffer.from('blocked')))
  await assert.rejects(vault.relocate(async () => destination))
  release()
  await moving
  assert.equal(vault.root, destination)
  vault.update(note.id, { title: 'Moved' })
  assert.match(readFileSync(join(destination, note.id, 'transcript.txt'), 'utf8'), /Moved/)
  await assert.rejects(
    vault.erase(async () => {
      throw Error('cancelled')
    }),
  )
  vault.update(note.id, { title: 'Still writable' })
  await vault.erase(async (files) => {
    assert.throws(() => vault.update(note.id, { title: 'Blocked again' }))
    for (const file of files) rmSync(join(destination, file))
  })
  assert.throws(() => vault.update(note.id, { title: 'Cannot recreate erased files' }))
  assert.throws(() => vault.settings(vault.prefs))
})

test('Moves and encryption reject pending asynchronous attachment writes', async (t) => {
  const root = profile(t)
  const storage = await LibraryStorage.open(root, keychain)
  const id = entry('note', '', '').id
  mkdirSync(join(root, id))
  const pending = storage.writeAttachment(id + '/attachment-' + id + '.bin', Buffer.alloc(1024))
  await assert.rejects(storage.relocate(async () => root))
  await assert.rejects(storage.erase(async () => {}))
  await assert.rejects(storage.setEncryption(true))
  await pending
  await storage.relocate(async () => root)
})
