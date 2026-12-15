import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { entry, type Topic } from '../desktop/domain'
import { Vault } from '../desktop/vault'
import { customTypeNames, objectIndex, topicKey } from '../desktop/objects'
import { planTopicTypeChange, typeCatalog } from '../desktop/topic-types'

test('Type management persists empty types, then renames and merges all references without deleting occurrences', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'resona-types-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const keys = {
    isAsyncEncryptionAvailable: async () => true,
    encryptStringAsync: async (s: string) => Buffer.from(s),
    decryptStringAsync: async (b: Buffer) => ({ result: b.toString(), shouldReEncrypt: false }),
  }
  const open = () => Vault.open(dir, keys)
  let v = await open()
  const edit = (change: Parameters<typeof v.changeTopicType>[0]) =>
    v.changeTopicType(change, v.revision, new Set())
  edit({ kind: 'save', name: '  Companies ', icon: 'Building2', color: 'pink' })
  v = await open()
  assert.deepEqual(customTypeNames(v.all(), v.prefs.topicStyles), ['Companies'])
  assert.throws(() => edit({ kind: 'save', name: 'COMPANIES', icon: 'Folder', color: 'blue' }))
  const one: Topic = {
    id: 'a',
    title: 'Atlas',
    at: 48,
    type: 'custom',
    customType: 'Companies',
    aliases: ['A'],
    related: ['c'],
    evidence: [{ quote: 'Atlas', at: 48, channel: 'mic' }],
  }
  const two: Topic = { id: 'b', title: 'Atlas', at: 0, type: 'project', origin: 'manual' }
  const person: Topic = { id: 'c', title: 'Alice', at: 12, type: 'person', related: ['a'] }
  const pending: Topic = { ...one, id: 'd', title: 'Beta', customType: 'COMPANIES' }
  const source = v.put({
    ...entry('meeting', 'Meeting', ''),
    notes: 'notes',
    status: 'ready',
    objects: [one, person],
    suggestions: [pending],
  })
  const standalone = v.put({
    ...entry('note', 'Atlas', ''),
    status: 'ready',
    objects: [two],
    objectRecord: true,
  })
  const third = v.put({
    ...entry('note', 'Third', ''),
    status: 'ready',
    objects: [{ ...one, title: 'Third', id: 'third' }],
    objectRecord: true,
  })
  assert.throws(() => edit({ kind: 'remove', source: 'custom:companies' }))
  const rename = {
    kind: 'save',
    source: 'custom:companies',
    name: 'Clients',
    icon: 'Users',
    color: 'green',
  } as const
  assert.throws(() => v.changeTopicType(rename, v.revision, new Set([third.id])))
  assert.throws(() => v.changeTopicType(rename, v.revision - 1, new Set()))
  assert.equal(v.get(source.id), source)
  edit(rename)
  assert.equal(v.get(source.id).suggestions![0].customType, 'Clients')
  assert.equal(v.get(third.id).objects[0].customType, 'Clients')
  assert.equal(v.prefs.topicStyles[0].icon, 'Users')
  assert.equal(v.prefs.topicStyles[0].color, 'green')
  edit({ kind: 'save', source: 'project', icon: 'Star', color: 'blue' })
  edit({ kind: 'merge', source: 'custom:clients', target: 'project' })
  v = await open()
  const current = v.get(source.id)
  assert.equal(current.notes, 'notes')
  assert.equal(current.suggestions![0].type, 'project')
  assert.deepEqual(
    current.objects,
    [{ ...one, type: 'project', customType: undefined }, person].map((o) =>
      JSON.parse(JSON.stringify(o)),
    ),
  )
  assert.equal(v.get(third.id).objects[0].type, 'project')
  assert.equal(v.get(standalone.id).updatedAt, standalone.updatedAt)
  assert.ok(current.updatedAt > source.updatedAt)
  assert.equal(current.syncDeletedObjects, undefined)
  const group = objectIndex(v.all()).groups.get(topicKey(two))!
  assert.equal(group.occurrences.length, 2)
  assert.equal(group.primary.entry.id, standalone.id)
  assert.ok(group.links.has(topicKey(person)))
  assert.deepEqual(customTypeNames(v.all(), v.prefs.topicStyles), [])
  assert.equal(v.prefs.topicStyles[0].icon, 'Star')
})

test('Empty custom types can be removed and structural types are protected from bulk conversion', () => {
  const styles = planTopicTypeChange([], [], {
    kind: 'save',
    name: 'Client',
    color: 'accent',
    icon: 'User',
  }).styles
  assert.equal(typeCatalog([], styles).find((type) => type.key === 'custom:client')?.count, 0)
  for (const key of ['task', 'file', 'link', 'custom:absent', 'project']) {
    assert.throws(() =>
      planTopicTypeChange([], styles, { kind: 'merge', source: 'project', target: key }),
    )
    assert.throws(() =>
      planTopicTypeChange([], styles, { kind: 'merge', source: key, target: 'project' }),
    )
  }
  assert.deepEqual(
    planTopicTypeChange([], styles, { kind: 'remove', source: 'custom:client' }).styles,
    [],
  )
})
