import { test, type TestContext } from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { entry } from '../desktop/domain'
import { RecordingDetails } from '../desktop/recording-details'
import { validWebLink, webLinks } from '../desktop/materials'
import { topicKey, topicValid } from '../desktop/objects'
import { Vault } from '../desktop/vault'

const keychain = {
  isAsyncEncryptionAvailable: async () => true,
  encryptStringAsync: async (key: string) => Buffer.from(key).reverse(),
  decryptStringAsync: async (data: Buffer) => ({
    result: Buffer.from(data).reverse().toString(),
    shouldReEncrypt: false,
  }),
}
async function fixture(t: TestContext) {
  const root = mkdtempSync(join(tmpdir(), 'resona-details-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const vault = await Vault.open(root, keychain)
  const item = vault.put({ ...entry('meeting', 'Meeting', 'test'), titleSource: 'default' })
  const details = new RecordingDetails(
    vault,
    item.id,
    () => {},
    (error) => assert.fail(String(error)),
    () => Buffer.from('local thumb'),
  )
  return { root, vault, id: item.id, details }
}
test('capture finish waits for attachments, preserves last input, and keeps originals and thumbnails local and encrypted', async (t) => {
  const { root, vault, id, details } = await fixture(t)
  const original = join(root, 'document.txt')
  writeFileSync(original, 'original document')
  const attached = details.attach(
    [{ path: original }, { name: 'shot.png', bytes: Buffer.from('local image') }],
    120,
  )
  details.edit({ title: ' Project   review ' })
  details.edit({ notes: 'Instead of a list, emphasize tomorrow. https://example.com/Plan?a=1&b=2.' })
  assert.equal(details.view(vault.get(id)).title, 'Project review')
  await details.finish()
  await attached
  const live = details.view(vault.get(id))
  assert.ok(live.objects[1].file!.preview?.startsWith('data:image/jpeg;base64,'))
  const saved = vault.update(id, { status: 'pending' })
  assert.equal(saved.titleSource, 'manual')
  assert.match(saved.recordingNotes!, /emphasize tomorrow/)
  assert.equal(saved.notes, '')
  assert.deepEqual(
    saved.objects.map((o) => o.type),
    ['file', 'file', 'link'],
  )
  assert.equal(saved.objects[2].url, 'https://example.com/Plan?a=1&b=2')
  const [doc, shot] = saved.objects.map((o) => o.file!)
  assert.equal(vault.attachment(id, doc.id)?.toString(), 'original document')
  assert.equal(vault.attachment(id, shot.id, true)?.toString(), 'local thumb')
  assert.equal(details.view(saved).objects[1].file!.preview, undefined)
  assert.doesNotMatch(
    JSON.stringify(await vault.store().list()),
    /local thumb|local image|original document|preview|data:image|resona-details-/,
  )
  assert.deepEqual(await vault.store().listAudio(id), [])
  assert.equal(readdirSync(join(root, 'Objects', 'file')).length, 2)
  assert.equal(readdirSync(join(root, 'Objects', 'link')).length, 1)
  await vault.setEncryption(true)
  for (const name of readdirSync(join(root, id))) {
    assert.ok(name.endsWith('.box'))
    assert.doesNotMatch(
      readFileSync(join(root, id, name), 'utf8'),
      /original document|local image|local thumb/,
    )
  }
  const next = await Vault.open(root, keychain)
  assert.equal(next.attachment(id, shot.id)?.toString(), 'local image')
  await next.setEncryption(false)
  assert.equal(next.attachment(id, shot.id, true)?.toString(), 'local thumb')
  next.update(id, { objects: [saved.objects[0], saved.objects[2]] })
  assert.equal(next.attachment(id, shot.id), undefined)
  assert.deepEqual(readdirSync(join(root, id)).sort(), [`attachment-${doc.id}.bin`, 'transcript.txt'])
  assert.match(readFileSync(join(root, id, 'transcript.txt'), 'utf8'), /emphasize tomorrow/)
  assert.equal(readFileSync(original, 'utf8'), 'original document')
})

test('editing a Markdown attachment preserves its object, encoding and library encryption', async (t) => {
  const { root, vault, id, details } = await fixture(t)
  const source = '\ufeff# Heading\r\n\r\n| A | B |\r\n| --- | --- |\r\n| 1 | 2 |\r\n'
  await details.attach([{ name: 'notes.md', bytes: Buffer.from(source) }], 10)
  await details.finish()
  const current = vault.update(id, { status: 'ready' })
  const topic = current.objects[0]
  const file = topic.file!
  const before = vault.readMarkdownAttachment(id, file.id)
  assert.equal(before.text, source)
  await vault.setEncryption(true)
  vault.update(id, { title: 'Updated recording' })
  assert.throws(() => vault.saveMarkdownAttachment(id, file.id, before.revision, 'stale'))
  const { revision } = vault.readMarkdownAttachment(id, file.id)
  const change = source.slice(1).replaceAll('\r\n', '\n').replace('| 1 | 2 |', '| 3 | 4 |')
  assert.equal(vault.saveMarkdownAttachment(id, file.id, revision, change), true)
  const next = await Vault.open(root, keychain)
  const edited = next.get(id).objects[0]
  assert.equal(edited.id, topic.id)
  assert.equal(edited.file!.name, file.name)
  assert.equal(
    next.readMarkdownAttachment(id, edited.file!.id).text,
    source.replace('| 1 | 2 |', '| 3 | 4 |'),
  )
  assert.equal(existsSync(join(root, id, 'attachment-' + file.id + '.bin.box')), false)
})

test('discard removes unpublished drafts, audio and files, even when another batch is starting', async (t) => {
  const { root, vault, id, details } = await fixture(t)
  details.edit({ notes: 'Keep this private' })
  vault.audio(id, 'mic-000001.flac', Buffer.from('test audio'))
  await details.attach([{ name: 'draft.txt', bytes: Buffer.from('draft') }], 0)
  assert.deepEqual(await vault.store().list(), [])
  const pending = details.attach([{ name: 'draft.txt', bytes: Buffer.from('second') }], 20)
  details.discard()
  await details.finish()
  await pending
  assert.deepEqual(await vault.store().list(), [])
  assert.equal(existsSync(join(root, id)), false)
  assert.equal(existsSync(join(root, id + '.json')), false)
  assert.throws(() => details.edit({ title: 'stale' }))
  assert.deepEqual((await Vault.open(root, keychain)).all(), [])
})

test('attachment batches roll back on error, keep duplicate names distinct and remove only the chosen file', async (t) => {
  const { root, id, vault, details } = await fixture(t)
  const file = { name: 'notes.md', bytes: Buffer.from('one') }
  await assert.rejects(details.attach([file, { path: join(root, 'missing') }], 0))
  assert.deepEqual(readdirSync(join(root, id)), [])
  await details.attach([file, { ...file, bytes: Buffer.from('two') }], 0)
  const [a, b] = vault.get(id).objects
  assert.notEqual(topicKey(a), topicKey(b))
  assert.equal(topicValid({ ...a, file: { ...a.file, id: '../../settings' } }), false)
  details.remove(a.id)
  assert.equal(vault.attachment(id, b.id)?.toString(), 'two')
  assert.equal(vault.get(id).syncDeletedObjects, undefined)
  await details.finish()
  vault.update(id, { status: 'ready' })
  assert.throws(() => vault.discardRecording(id))
})

test('web links keep punctuation in paths and exclude credentials, non-web schemes and duplicates', () => {
  assert.deepEqual(
    webLinks(
      'Plan (https://a.example/One_(v2)). https://a.example/One_(v2) https://a.example/one «https://b.example/x?foo=1#hi»',
    ),
    ['https://a.example/One_(v2)', 'https://a.example/one', 'https://b.example/x?foo=1#hi'],
  )
  for (const value of [
    'file:///tmp/test',
    'javascript:1',
    'https://user:pass@example.com',
    'https://',
    'https://host/\nabc',
  ])
    assert.equal(validWebLink(value), false)
})

test('closing a capture flushes the pending draft and rejects late edits', async (t) => {
  const { vault, id, details } = await fixture(t)
  details.edit({ title: 'Weekly', notes: 'First draft' })
  details.edit({ notes: 'Edited by hand.' })
  await details.finish()
  vault.update(id, { status: 'pending' })
  assert.throws(() => details.edit({ notes: 'Late edit' }))
  assert.equal(vault.get(id).title, 'Weekly')
  assert.equal(vault.get(id).recordingNotes, 'Edited by hand.')
})
