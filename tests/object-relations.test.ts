import assert from 'node:assert/strict'
import { test } from 'node:test'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { entry, type Topic } from '../desktop/domain'
import { Vault } from '../desktop/vault'
import { objectIndex, topicKey } from '../desktop/objects'
import { objectMentionIds, unlinkObjectMentions } from '../desktop/object-mentions'

const keychain = {
  isAsyncEncryptionAvailable: async () => false,
  encryptStringAsync: async (value: string) => Buffer.from(value),
  decryptStringAsync: async (value: Buffer) => ({ result: value.toString(), shouldReEncrypt: false }),
}
test('Object mentions follow Markdown links, not code or escaped lookalikes', () => {
  const text =
    'With [@Anna **A**](#resona-object-a) and [@B][ref].\n\n' +
    '`[@fake](#resona-object-x)`\n\n```\n[@fake](#resona-object-y)\n```\n\n' +
    '\\[@fake](#resona-object-z)\n\n[ref]: #resona-object-b'
  assert.deepEqual(objectMentionIds(text), ['a', 'b'])
  const unlinked = unlinkObjectMentions(text, new Set(['a', 'b']))
  assert.ok(unlinked.startsWith('With Anna **A** and B.'))
  assert.ok(unlinked.includes('`[@fake](#resona-object-x)`'))
  assert.deepEqual(objectMentionIds(unlinked), [])
})

test('Unlink removes both directions and grouped references, persists and transfers through sync', async (t) => {
  const local = mkdtempSync(join(tmpdir(), 'resona-relations-'))
  const remote = mkdtempSync(join(tmpdir(), 'resona-relations-'))
  t.after(() => {
    assert.ok(local.startsWith(join(tmpdir(), 'resona-relations-')))
    assert.ok(remote.startsWith(join(tmpdir(), 'resona-relations-')))
    rmSync(local, { recursive: true, force: true })
    rmSync(remote, { recursive: true, force: true })
  })
  const vault = await Vault.open(local, keychain)
  const other = await Vault.open(remote, keychain)
  const a: Topic = { id: 'a', title: 'Anna', type: 'person', at: 0, related: ['b'] }
  const b: Topic = {
    id: 'b',
    title: 'Ben',
    type: 'person',
    at: 0,
    description: 'Ask [@Anna](#resona-object-a) and keep this sentence.',
  }
  const record = (object: Topic) =>
    vault.put({
      ...entry('note', object.title, ''),
      status: 'ready',
      objectRecord: true,
      objects: [object],
    })
  const first = record(a)
  const second = vault.put({
    ...entry('meeting', 'Ben source', ''),
    status: 'ready',
    objects: [b, { id: 'spare', title: 'Removed in same draft', type: 'term', at: 0 }],
  })
  const occurrence = vault.put({
    ...entry('meeting', 'Duplicate source', ''),
    status: 'ready',
    objects: [{ ...a, id: 'a2', related: ['b'] }],
    objectLinks: [{ topicId: 'b', at: 0, related: ['a2'] }],
  })
  for (const item of await vault.store().list()) await other.store().put(item)
  const relation = (v: Vault) => [...objectIndex(v.all()).groups.get(topicKey(a))!.links]
  assert.deepEqual(relation(other), [topicKey(b)])
  const revision = vault.revision
  // All affected records must be editable before any changes are written.
  assert.throws(() =>
    vault.unlinkRelations([{ sourceId: 'b', targetId: 'a' }], new Set([occurrence.id])),
  )
  assert.equal(vault.revision, revision)
  assert.equal(vault.get(second.id).objects[0].description, b.description)
  vault.unlinkRelations([{ sourceId: 'b', targetId: 'a' }], new Set(), {
    id: second.id,
    patch: { objects: [{ ...b, title: 'Ben revised' }] },
  })
  assert.deepEqual(relation(vault), [])
  assert.equal(vault.get(second.id).objects[0].description, 'Ask Anna and keep this sentence.')
  assert.equal(vault.get(second.id).objects[0].title, 'Ben revised')
  const removed = vault.get(second.id).syncDeletedObjects
  assert.ok(Array.isArray(removed))
  assert.equal(removed[0].object.id, 'spare')
  for (const before of [first, second, occurrence])
    assert.ok(vault.get(before.id).updatedAt > before.updatedAt)
  assert.deepEqual(vault.get(occurrence.id).objectLinks?.[0].related, [])
  for (const item of await vault.store().list()) await other.store().put(item)
  const reopened = await Vault.open(remote, keychain)
  assert.deepEqual(relation(reopened), [])
  assert.equal(reopened.get(second.id).objects[0].description, 'Ask Anna and keep this sentence.')
  // Removing just a mention removes its derived edge without an explicit relation field.
  vault.update(second.id, { objects: [{ ...b, description: '[@Anna](#resona-object-a)' }] })
  assert.deepEqual(relation(vault), [topicKey(b)])
  vault.update(second.id, { objects: [{ ...b, description: 'Anna' }] })
  assert.deepEqual(relation(vault), [])

  // Deleting the target itself also detaches mentions in ordinary notes.
  vault.update(second.id, {
    objects: [{ ...b, related: ['a'] }],
    notes: 'Review with [@Anna](#resona-object-a) and [@Ben](#resona-object-b).',
    recordingNotes: '@Anna and @Ben',
    recordingMentions: [
      { from: 0, to: 5, href: '#resona-object-a' },
      { from: 10, to: 14, href: '#resona-object-b' },
    ],
  })
  vault.unlinkRelations([], new Set(), { id: first.id, remove: true })
  assert.throws(() => vault.get(first.id))
  assert.equal(vault.get(second.id).notes, 'Review with Anna and [@Ben](#resona-object-b).')
  assert.equal(vault.get(second.id).objects[0].description, 'Ask Anna and keep this sentence.')
  assert.deepEqual(vault.get(second.id).objects[0].related, [])
  for (const item of await vault.store().list()) await reopened.store().put(item)
  assert.equal(reopened.get(second.id).notes, vault.get(second.id).notes)
  assert.equal(reopened.get(second.id).recordingNotes, 'Anna and @Ben')
  assert.deepEqual(reopened.get(second.id).recordingMentions, [
    { from: 9, to: 13, href: '#resona-object-b' },
  ])
  assert.throws(() => reopened.get(first.id))
})
