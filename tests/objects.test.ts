import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { Jobs } from '../desktop/processing'
import { analysisNotes, analyze, mergeAnalyzedObjects } from '../desktop/analysis'
import { defaults, entry, type Topic } from '../desktop/domain'
import { objectIndex, topicKey } from '../desktop/objects'
import { Vault } from '../desktop/vault'

const keychain = {
  isAsyncEncryptionAvailable: async () => true,
  encryptStringAsync: async (s: string) => Buffer.from(s),
  decryptStringAsync: async (b: Buffer) => ({ result: b.toString(), shouldReEncrypt: false }),
}

test('Analysis keeps exact source evidence and stable links through repeated indexing', async (t) => {
  const recording = entry('meeting', 'Planning', '')
  recording.segments = [
    { start: 700, end: 1000, channel: 'system', text: 'Anna will launch Atlas.' },
    { start: 1300, end: 1700, channel: 'mic', text: 'Anna owns Atlas.' },
  ]
  const fetch = t.mock.method(globalThis, 'fetch', async (_input: unknown, init?: RequestInit) => {
    const request = JSON.parse(String(init?.body))
    assert.deepEqual(JSON.parse(request.messages[1].content).customTypes, ['Milestone'])
    return Response.json({
      choices: [
        {
          message: {
            content: JSON.stringify({
              summary: 'Anna will launch Atlas.',
              objects: [
                {
                  type: 'person',
                  title: 'Anna',
                  line: 0,
                  quote: 'Anna will launch Atlas.',
                  related: [2, 4],
                },
                { type: 'person', title: ' anna ', line: 1, quote: 'Anna owns Atlas.' },
                { type: 'project', title: 'Atlas', line: 0, quote: 'launch Atlas' },
                {
                  type: 'custom',
                  customType: 'milestone',
                  title: 'Atlas launch',
                  line: 0,
                  quote: 'launch Atlas',
                },
                {
                  type: 'fact',
                  title: 'Unconfirmed budget',
                  line: 0,
                  quote: 'The budget is one million',
                },
              ],
            }),
          },
        },
      ],
    })
  })
  const prefs = {
    ...defaults,
    showObjects: true,
    keys: { openai: 'fake', polza: '', openrouter: '', deepseek: '', token: '', passphrase: '' },
  }
  const result = await analyze(prefs, recording, ['Milestone'])
  assert.equal(fetch.mock.callCount(), 1)
  assert.deepEqual(
    result.objects.map((topic) => topic.title),
    ['Anna', 'Atlas', 'Atlas launch'],
  )
  assert.deepEqual(
    result.objects[0].evidence?.map(({ at, channel }) => [at, channel]),
    [
      [700, 'system'],
      [1300, 'mic'],
    ],
  )
  assert.deepEqual(result.objects[0].related, [result.objects[1].id])
  assert.equal(result.objects[2].customType, 'Milestone')

  const existing: Topic = {
    id: 'existing',
    type: 'person',
    title: 'Anna',
    at: 700,
    description: 'Manual note',
  }
  const initial = mergeAnalyzedObjects([existing], result.objects)
  const again = mergeAnalyzedObjects(initial, (await analyze(prefs, recording, ['Milestone'])).objects)
  assert.deepEqual(again, initial)
  assert.equal(again[0].id, existing.id)
  assert.equal(again[0].description, 'Manual note')
  assert.equal(analysisNotes('Manual\n\nEarlier', 'Earlier', result.notes), 'Manual\n\n' + result.notes)
  assert.equal(analysisNotes('Edited summary', 'Earlier', result.notes), 'Edited summary')
})

test('Standalone custom objects round-trip through the encrypted sync entry format', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'resona-objects-'))
  const remote = mkdtempSync(join(tmpdir(), 'resona-objects-'))
  t.after(() => {
    rmSync(dir, { recursive: true, force: true })
    rmSync(remote, { recursive: true, force: true })
  })
  const vault = await Vault.open(dir, keychain)
  await vault.setEncryption(true)
  const other = await Vault.open(remote, keychain)
  const source = entry('meeting', 'Project review', '')
  const followup = entry('meeting', 'Follow-up', '')
  const person: Topic = { id: 'person', title: 'Anna', type: 'person', at: 0 }
  const object: Topic = {
    id: 'object',
    type: 'custom',
    customType: 'Milestone',
    title: 'Private Atlas launch',
    origin: 'manual',
    related: [person.id],
    at: 0,
  }
  const manual = vault.put({
    ...entry('note', object.title, ''),
    status: 'ready',
    objectRecord: true,
    objects: [object],
  })
  vault.put({ ...source, status: 'ready', objects: [person] })
  vault.put({
    ...followup,
    status: 'ready',
    objects: [{ ...person, id: 'followup-person', title: ' anna ' }],
    objectLinks: [{ topicId: object.id, at: 0, noteQuote: 'Launch' }],
  })
  assert(!readFileSync(join(dir, manual.id + '.box')).includes(object.title))
  for (const item of await vault.store().list()) await other.store().put(item)
  const reopened = await Vault.open(remote, keychain)
  assert.equal(reopened.get(manual.id).objectRecord, true)
  const graph = objectIndex(reopened.all())
  const sources = graph.groups.get(topicKey(object))!.occurrences.filter((o) => o.reference)
  assert.equal(sources.length, 1)
  assert.equal(sources[0].entry.id, followup.id)
  assert.equal(sources[0].topic.noteQuote, 'Launch')
  assert.equal(graph.occurrences.length, 3)
  assert.deepEqual([...graph.groups.get(topicKey(object))!.links], [topicKey(person)])
  assert.deepEqual([...graph.groups.get(topicKey(person))!.links], [topicKey(object)])
  assert.equal(graph.groups.get(topicKey(person))!.occurrences.length, 2)
  reopened.remove(source.id)
  assert.equal(objectIndex(reopened.all()).groups.get(topicKey(object))!.links.size, 0)
})

test('Analysis requests and retains only enabled types, including preference changes in flight', async (t) => {
  const recording = entry('meeting', 'Planning', '')
  recording.segments = [{ start: 0, end: 1000, channel: 'mic', text: 'Anna will launch Atlas.' }]
  let prefs = {
    ...defaults,
    keys: { openai: 'fake', polza: '', openrouter: '', deepseek: '', token: '', passphrase: '' },
  }
  let disableInFlight = false
  t.mock.method(globalThis, 'fetch', async (_input: unknown, init?: RequestInit) => {
    const request = JSON.parse(String(init?.body))
    const content = JSON.parse(request.messages[1].content)
    assert.deepEqual(content.customTypes, prefs.showObjects ? ['Private type'] : undefined)
    if (!prefs.showObjects) {
      assert(!request.messages[0].content.includes('person|project'))
      assert.equal(content.existingObjects, undefined)
      assert.deepEqual(content.existingTasks, prefs.showTasks ? [] : undefined)
    }
    if (!prefs.showObjects && !prefs.showTasks) {
      assert(!request.messages[0].content.includes('"objects"'))
      return Response.json({ choices: [{ message: { content: '{"summary":"Summary"}' } }] })
    }
    if (disableInFlight) prefs = { ...prefs, showObjects: false, showTasks: false }
    return Response.json({
      choices: [
        {
          message: {
            content: JSON.stringify({
              summary: 'Summary',
              objects: [
                { type: 'person', title: 'Anna', line: 0, quote: 'Anna', related: [1] },
                {
                  type: 'task',
                  title: 'Launch Atlas',
                  line: 0,
                  quote: 'Anna will launch Atlas.',
                  related: [0],
                },
              ],
            }),
          },
        },
      ],
    })
  })
  for (const [showObjects, showTasks] of [
    [false, false],
    [false, true],
    [true, false],
    [true, true],
  ]) {
    prefs = { ...prefs, showObjects, showTasks }
    const result = await analyze(prefs, recording, ['Private type'], () => prefs)
    assert.deepEqual(
      result.objects.map((topic) => topic.type),
      [...(showObjects ? ['person'] : []), ...(showTasks ? ['task'] : [])],
    )
    assert.equal(result.notes, 'Summary')
    if (result.objects.length === 1) assert.equal(result.objects[0].related, undefined)
  }
  prefs = { ...prefs, showObjects: true, showTasks: true }
  disableInFlight = true
  assert.deepEqual((await analyze(prefs, recording, ['Private type'], () => prefs)).objects, [])
})

test('Untitled manual tasks keep separate groups and UUID relations in both languages', () => {
  for (const title of ['Новая задача', 'New task']) {
    const project: Topic = { id: 'project', type: 'project', title: 'Atlas', at: 0 }
    const first: Topic = {
      id: 'first-task',
      type: 'task',
      title,
      at: 0,
      origin: 'manual',
      description: 'First independent task',
      related: [project.id],
    }
    const second: Topic = {
      id: 'second-task',
      type: 'task',
      title,
      at: 0,
      origin: 'manual',
      tags: ['second'],
    }
    const firstEntry = { ...entry('note', title, ''), objects: [first], objectRecord: true as const }
    const secondEntry = { ...entry('note', title, ''), objects: [second], objectRecord: true as const }
    const source = { ...entry('meeting', 'Planning', ''), objects: [project] }
    const index = objectIndex([firstEntry, secondEntry, source])
    assert.notEqual(topicKey(first), topicKey(second))
    assert.equal(
      topicKey(first),
      topicKey({ ...first, title: title === 'New task' ? 'Новая задача' : 'New task' }),
    )
    assert.equal(index.groups.get(topicKey(first))!.occurrences.length, 1)
    assert.equal(index.groups.get(topicKey(second))!.occurrences.length, 1)
    assert.deepEqual([...index.groups.get(topicKey(first))!.links], [topicKey(project)])
    assert.equal(index.groups.get(topicKey(second))!.links.size, 0)
    assert.deepEqual([...index.groups.get(topicKey(project))!.links], [topicKey(first)])
    const afterRemoval = objectIndex([{ ...firstEntry, deleted: true }, secondEntry, source])
    assert.equal(afterRemoval.groups.get(topicKey(second))!.primary.topic.id, second.id)
    assert.equal(afterRemoval.groups.get(topicKey(project))!.links.size, 0)
    const renamed = { ...first, title: 'Ship Atlas' }
    const afterRename = objectIndex([{ ...firstEntry, objects: [renamed] }, secondEntry, source])
    assert.deepEqual([...afterRename.groups.get(topicKey(project))!.links], [topicKey(renamed)])
    assert.equal(afterRename.groups.get(topicKey(second))!.links.size, 0)
  }
  const named: Topic = { id: 'named-first', type: 'task', title: 'Ship Atlas', at: 0, origin: 'manual' }
  assert.equal(topicKey(named), topicKey({ ...named, id: 'named-second', title: ' ship atlas ' }))
  const person: Topic = {
    id: 'person-first',
    type: 'person',
    title: 'New task',
    at: 0,
    origin: 'manual',
  }
  assert.equal(topicKey(person), topicKey({ ...person, id: 'person-second' }))
})

test('Automatic analysis links a known object once without a second model call or changes to its owner', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'resona-automatic-links-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const v = await Vault.open(dir, keychain)
  const settings = {
    ...v.prefs,
    showObjects: true,
    objectMode: 'automatic' as const,
    keys: { ...v.prefs.keys, openai: 'fixture' },
  }
  v.settings({ ...settings, keys: v.prefs.keys })
  const project: Topic = { type: 'project', title: 'Atlas', at: 0, id: 'p', aliases: ['New North'] }
  const owner = v.put({
    ...entry('note', 'Atlas', ''),
    objectRecord: true,
    objects: [project],
    status: 'ready',
  })
  const quote = 'Decision on New North'
  const meeting = v.put({
    ...entry('meeting', 'Review', ''),
    status: 'ready',
    segments: [{ start: 12, end: 50, text: quote, channel: 'system' }],
  })
  const request = t.mock.method(globalThis, 'fetch', async (_url: unknown, init?: RequestInit) => {
    const payload = JSON.parse(JSON.parse(String(init?.body)).messages[1].content)
    assert.deepEqual(payload.existingObjects, [{ type: 'project', title: 'Atlas' }])
    return Response.json({
      choices: [
        {
          message: {
            content: JSON.stringify({
              summary: 'Reviewed',
              objects: [{ type: 'project', title: 'New North', quote, line: 0 }],
            }),
          },
        },
      ],
    })
  })
  const jobs = new Jobs(
    v,
    dir,
    () => {},
    () => {},
    () => {},
  )
  for (const round of [1, 2]) {
    await jobs.index(meeting.id, settings)
    assert.equal(request.mock.callCount(), round)
    const result = v.get(meeting.id)
    assert.equal(result.objectLinks?.length, 1)
    assert.equal(result.objectLinks[0].topicId, 'p')
    assert.equal(result.objectLinks[0].evidence?.[0].quote, quote)
    assert.equal(result.objects.length, 0)
    assert.equal(result.suggestions, undefined)
    assert.deepEqual(v.get(owner.id), owner)
  }
})
