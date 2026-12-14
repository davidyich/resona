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
