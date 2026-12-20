import { test } from 'node:test'
import assert from 'node:assert/strict'
import { defaults, entry, type Settings } from '../desktop/domain'
import { LibraryIndex } from '../desktop/retrieval'
import { ask } from '../desktop/assistant'
const prefs = { ...defaults, showObjects: true }
const settings = {
  ...prefs,
  assistantEnabled: true,
  assistantProvider: 'openai',
  assistantModel: 'test-model',
  objectMode: 'review',
  keys: { openai: 'fake', polza: '', openrouter: '', deepseek: '', token: '', passphrase: '' },
} as Settings

test('Local index finds RU/EN fragments, updates and removes entries and respects object visibility', () => {
  const index = new LibraryIndex()
  const note = entry('meeting', 'Planning', '')
  note.segments = [
    { text: 'Обсудили запуск проекта Atlas tomorrow.', channel: 'mic', start: 4000, end: 5000 },
  ]
  const object = {
    ...entry('note', 'Secret task', ''),
    objectRecord: true as const,
    objects: [{ id: 'task', type: 'task' as const, title: 'Secret task', at: 0 }],
  }
  assert.equal(index.search([note, object], prefs, 'Atlas')[0].at, 4000)
  assert.equal(index.search([note], prefs, 'проекта')[0].id, note.id)
  assert.equal(index.search([object], { ...prefs, showTasks: false }, 'Secret').length, 0)
  assert.equal(index.search([object], prefs, 'Secret')[0].objectId, 'task')
  note.notes = 'Updated budget'
  assert.equal(index.search([note], prefs, 'budget')[0].snippet, 'Updated budget')
  assert.equal(index.search([], prefs, 'budget').length, 0)
  assert.equal(index.search([note], prefs, 'Atlas', 0).length, 0)
})

test('Assistant requires opt-in and key; sends bounded excerpts and only returns validated proposals', async (t) => {
  const index = new LibraryIndex()
  const note = entry('note', 'Atlas', '')
  note.notes = 'Atlas relevant content. '.repeat(2000)
  const other = entry('note', 'Private unrelated', '')
  other.notes = 'DO NOT SEND THIS UNRELATED TEXT'
  let body = ''
  const request = t.mock.method(globalThis, 'fetch', async (_input: unknown, init?: RequestInit) => {
    body = String(init?.body)
    return Response.json({
      choices: [
        {
          message: {
            content: JSON.stringify({
              answer: 'Proposal [1]',
              proposal: {
                type: 'task',
                title: 'Atlas',
                id: 'untrusted',
                at: -100,
                related: ['secret'],
                durationMinutes: 17,
                scheduledAt: 'tomorrow',
                priority: 'high',
              },
            }),
          },
        },
      ],
    })
  })
  await assert.rejects(ask(index, [note], { ...settings, assistantEnabled: false }, 'Atlas', []))
  await assert.rejects(
    ask(index, [note], { ...settings, keys: { ...settings.keys, openai: '' } }, 'Atlas', []),
  )
  assert.equal(request.mock.callCount(), 0)
  const result = await ask(index, [note, other], settings, 'Создай задачу Atlas', [])
  assert.equal(result.proposal?.title, 'Atlas')
  assert.notEqual(result.proposal?.id, 'untrusted')
  assert.equal(result.proposal?.at, 0)
  assert.equal(result.proposal?.related, undefined)
  assert.equal(result.proposal?.durationMinutes, undefined)
  assert.equal(result.proposal?.scheduledAt, undefined)
  assert(body.length < 15000)
  assert(!body.includes(other.notes))
  assert.equal(JSON.parse(body).model, 'test-model')
  assert.equal((await ask(index, [note], settings, 'Что известно об Atlas?', [])).proposal, undefined)
  assert.equal(
    (await ask(index, [note], { ...settings, objectMode: 'off' }, 'Создай задачу Atlas', [])).proposal,
    undefined,
  )
  assert.equal(
    (await ask(index, [note], { ...settings, showTasks: false }, 'Создай задачу Atlas', [])).proposal,
    undefined,
  )
})

test('Local index finds and refreshes recording notes independently from the generated summary', () => {
  const index = new LibraryIndex()
  const note = entry('meeting', 'Planning', '')
  note.notes = 'Generated summary'
  note.recordingNotes = 'User checklist context'
  const hits = index.search([note], prefs, 'checklist')
  assert.equal(hits[0].snippet, note.recordingNotes)
  assert.equal(hits[0].at, undefined)
  note.recordingNotes = 'Updated launch instructions'
  assert.equal(index.search([note], prefs, 'checklist').length, 0)
  assert.equal(index.search([note], prefs, 'launch')[0].snippet, note.recordingNotes)
})

test('explicit assistant references resolve visible current sources only, including linked text files', async (t) => {
  const index = new LibraryIndex()
  const meeting = entry('meeting', 'Quarterly review', '')
  meeting.status = 'ready'
  meeting.notes = 'The budget is 17.'
  meeting.objects = [
    { type: 'project', id: 'project', at: 10, title: 'Atlas', description: 'Source description' },
    {
      type: 'file',
      id: 'file',
      at: 0,
      title: 'Brief',
      file: { name: 'example.md', id: 'sample', mime: 'text/markdown', size: 10 },
    },
    {
      type: 'file',
      id: 'image',
      at: 0,
      title: 'Image',
      file: { name: 'image.png', id: 'picture', mime: 'image/png', size: 100 },
    },
  ]
  const unrelated = entry('note', 'Atlas', '')
  unrelated.status = 'ready'
  unrelated.notes = 'Hidden unrelated material'
  const context = [meeting, unrelated]
  let payload: any
  const fetch = t.mock.method(globalThis, 'fetch', async (_url: unknown, init?: RequestInit) => {
    const messages = JSON.parse(String(init?.body)).messages
    payload = JSON.parse(messages[1].content)
    return Response.json({
      choices: [{ message: { content: JSON.stringify({ answer: 'Answer [1]' }) } }],
    })
  })
  const refs = [
    { entryId: meeting.id },
    { entryId: meeting.id, topicId: 'project' },
    { entryId: meeting.id, topicId: 'file' },
    { entryId: meeting.id, topicId: 'image' },
  ]
  const result = await ask(index, context, settings, 'Atlas', [], refs, (id, fileId) => {
    assert.equal(id, meeting.id)
    assert.equal(fileId, 'sample')
    return Buffer.from('Bounded text from an attachment')
  })
  assert.equal(result.sources.length, 4)
  assert.equal(result.sources[1].objectId, 'project')
  assert.match(payload.sources[0].excerpt, /budget/)
  assert.match(payload.sources[1].excerpt, /Source description/)
  assert.match(payload.sources[2].excerpt, /Bounded text/)
  assert.doesNotMatch(JSON.stringify(payload), /Hidden unrelated material/)
  await assert.rejects(ask(index, context, { ...settings, showObjects: false }, 'Atlas', [], [refs[1]]))
  await assert.rejects(ask(index, context, settings, 'Atlas', [], [refs[0], refs[0]]))
  await assert.rejects(ask(index, context, settings, 'Atlas', [], [{ entryId: 'gone' }]))
  meeting.deleted = true
  await assert.rejects(ask(index, context, settings, 'Atlas', [], [refs[0]]))
  assert.equal(fetch.mock.callCount(), 1)
})

test('Assistant edits the referenced revision using its chat model and the unsaved draft', async (t) => {
  const index = new LibraryIndex()
  const note = entry('meeting', 'Planning', '')
  note.status = 'ready'
  note.notes = 'Previous saved version'
  const extra = entry('note', 'Project', '')
  extra.status = 'ready'
  extra.notes = 'Only this extra context'
  const target = { entryId: note.id, revision: note.updatedAt, notes: 'Current draft' }
  const attempt = (refs: { entryId: string }[], edit = target) =>
    ask(
      index,
      [note, extra],
      { ...settings, provider: 'deepseek' },
      'Add steps',
      [],
      refs,
      undefined,
      edit,
    )
  const request = t.mock.method(globalThis, 'fetch', async (_url: unknown, init?: RequestInit) => {
    const body = JSON.parse(String(init?.body))
    assert.equal(body.model, settings.assistantModel)
    const data = JSON.parse(body.messages[1].content)
    assert.equal(data.notes, target.notes)
    assert.match(data.sources[0].excerpt, /Only this extra context/)
    assert.doesNotMatch(JSON.stringify(data), /Previous saved version/)
    return Response.json({
      choices: [{ message: { content: JSON.stringify({ mode: 'append', text: 'Next steps' }) } }],
    })
  })
  const refs = [{ entryId: note.id }, { entryId: extra.id }]
  await assert.rejects(attempt([]))
  await assert.rejects(attempt(refs.slice(1)))
  await assert.rejects(attempt(refs, { ...target, revision: 0 }))
  const result = await attempt(refs)
  assert.equal(result.answer, 'Current draft\n\nNext steps')
  assert.equal(note.notes, 'Previous saved version')
  assert.equal(request.mock.callCount(), 1)
})
