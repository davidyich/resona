import assert from 'node:assert/strict'
import { test } from 'node:test'
import { entry } from '../desktop/domain'
import {
  hasSearchableRecordings,
  recordingFilters,
  resolveRecordingFilter,
} from '../ui/library-filters'

test('recording tabs reflect live content and show All only for multiple types', () => {
  const meeting = entry('meeting', 'Meeting', 'test')
  const note = entry('note', 'Note', 'test')
  const summary = { ...entry('meeting', 'Day', 'test'), dayKey: '2026-12-15' }
  assert.deepEqual(recordingFilters([]), [])
  assert.deepEqual(recordingFilters([meeting]), ['meeting'])
  assert.deepEqual(recordingFilters([note]), ['note'])
  assert.deepEqual(recordingFilters([summary]), ['summaries'])
  assert.deepEqual(recordingFilters([meeting, summary]), ['all', 'meeting', 'summaries'])
  assert.deepEqual(recordingFilters([meeting, note, summary]), ['all', 'meeting', 'note', 'summaries'])
})

test('removing the selected recording type resets the filter while preserving other sections', () => {
  const remaining = recordingFilters([entry('note', 'Note', 'test')])
  for (const previous of ['all', 'meeting', 'summaries'])
    assert.equal(resolveRecordingFilter(previous, remaining), 'note')
  assert.equal(resolveRecordingFilter('note', remaining), 'note')
  assert.equal(resolveRecordingFilter('note', []), 'all')
  for (const page of ['settings', 'calendar', 'objects', 'tasks', 'dictation', 'vocabulary'])
    assert.equal(resolveRecordingFilter(page, remaining), page)
})

test('deleted entries and object storage do not expose recording tabs or empty-library search', () => {
  const deleted = { ...entry('note', 'Deleted', 'test'), deleted: true }
  const object = { ...entry('note', 'Object', 'test'), objectRecord: true as const }
  const dictation = entry('dictation', 'Dictation', 'test')
  assert.deepEqual(recordingFilters([deleted, object, dictation]), [])
  assert.equal(hasSearchableRecordings([]), false)
  assert.equal(hasSearchableRecordings([deleted, object]), false)
  assert.equal(hasSearchableRecordings([deleted, object, dictation]), true)
})
