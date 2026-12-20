import test from 'node:test'
import assert from 'node:assert/strict'
import { defaults, entry } from '../desktop/domain'
import { LibraryIndex } from '../desktop/retrieval'
import {
  analyzedDescription,
  compactDescription,
  recordingDescription,
} from '../desktop/recording-description'

test('Object matches survive a matching recording and partial names, aliases and filenames are searchable', () => {
  const index = new LibraryIndex()
  const recording = entry('meeting', 'Launch discussion', '')
  recording.notes = 'Launch discussion with Alice'
  recording.objects = [
    { id: 'alice', title: 'Alice Adams', type: 'person', aliases: ['Алиса'], at: 100 },
    { id: 'launch', title: 'Launch project', type: 'project', description: 'Release notes', at: 200 },
    {
      id: 'file',
      title: 'Attached document',
      type: 'file',
      at: 0,
      file: { id: 'md', name: 'launch-checklist.md', size: 20, mime: 'text/markdown' },
    },
  ]
  const prefs = { ...defaults, showObjects: true }
  const hits = index.search([recording], prefs, 'launch')
  assert.ok(hits.some((hit) => !hit.objectId))
  assert.ok(hits.some((hit) => hit.objectId === 'launch'))
  assert.ok(hits.some((hit) => hit.objectId === 'file'))
  assert.equal(index.search([recording], prefs, 'Алис')[0].objectTitle, 'Alice Adams')
  assert.ok(index.search([recording], prefs, 'checklist')[0].objectId === 'file')
  assert.equal(index.search([recording], defaults, 'Алис').length, 0)
  recording.deleted = true
  assert.equal(index.search([recording], prefs, 'launch').length, 0)
})

test('Full results include more than 50 records and all matching locations; description invalidates the index', () => {
  const index = new LibraryIndex()
  const records = Array.from({ length: 75 }, (_, i) => entry('meeting', `Launch ${i}`, ''))
  assert.equal(index.search(records, defaults, 'Launch', Number.MAX_SAFE_INTEGER).length, 75)
  const item = records[0]
  item.description = 'Orchid milestones'
  assert.equal(index.search(records, defaults, 'Orchid')[0].id, item.id)
  item.description = 'Garden milestones'
  assert.equal(index.search(records, defaults, 'Orchid').length, 0)
  item.notes = 'Garden plan'
  item.segments = [{ start: 200, end: 500, channel: 'mic', text: 'Garden discussion' }]
  const hits = index.search(
    [item],
    defaults,
    'Garden',
    Number.MAX_SAFE_INTEGER,
    Number.MAX_SAFE_INTEGER,
  )
  assert.equal(hits.length, 3)
  assert.ok(hits.some((hit) => hit.at === 200))
  assert.deepEqual(
    new Set(hits.map((hit) => hit.field)),
    new Set(['description', 'notes', 'transcript']),
  )
})

test('Feed descriptions are short plain text and manual edits, including empty descriptions, survive analysis', () => {
  const item = entry('note', 'Launch', '')
  item.notes =
    '# Launch\n\n## Decisions\n\n**Ship** the [release](https://example.com) next week.\n\n' +
    'Long details. '.repeat(100)
  const preview = recordingDescription(item)
  assert.ok(preview.length <= 280)
  assert.ok(preview.startsWith('Ship the release next week.'))
  assert.doesNotMatch(preview, /[#*]|https:/)
  const generated = analyzedDescription(item, 'A concise overview.')
  assert.deepEqual(generated, { description: 'A concise overview.', descriptionSource: 'ai' })
  Object.assign(item, generated)
  assert.equal(recordingDescription(item), 'A concise overview.')
  item.descriptionSource = 'manual'
  item.description = ''
  assert.equal(recordingDescription(item), '')
  assert.deepEqual(analyzedDescription(item, 'Replacement'), {})
  assert.equal(compactDescription('Short description'), 'Short description')
})
