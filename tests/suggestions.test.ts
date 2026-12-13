import { test } from 'node:test'
import assert from 'node:assert/strict'
import { defaults, entry, type Topic } from '../desktop/domain'
import { newSuggestions, relevantObjectNames, reviewObjects } from '../desktop/suggestions'

const prefs = { ...defaults, showObjects: true, showTasks: true }
const topic = (id: string, title: string, related?: string[]): Topic => ({
  id,
  title,
  type: 'project',
  at: 0,
  related,
})

test('review checks the entire current database and preserves existing links', () => {
  const current = entry('meeting', 'Review', '')
  const old = topic('old', 'Existing', ['outside'])
  current.objects = [old]
  current.suggestions = [topic('a', 'New', ['b', 'c']), topic('b', 'Duplicate'), topic('c', 'Rejected')]
  const elsewhere = entry('note', 'Elsewhere', '')
  elsewhere.objects = [topic('other', ' DUPLICATE ')]
  const result = reviewObjects(current, ['a', 'b'], [current, elsewhere], prefs)
  assert.equal(result.suggestions, undefined)
  assert.equal(result.objects.length, 2)
  assert.equal(result.objects[0], old)
  assert.deepEqual(result.objects[0].related, ['outside'])
  assert.deepEqual(result.objects[1].related, [])
  assert.equal(current.suggestions.length, 3)
})

test('hidden types and dictations cannot add objects', () => {
  const current = entry('dictation', '', '')
  current.suggestions = [topic('a', 'New')]
  assert.deepEqual(reviewObjects(current, ['a'], [], prefs).objects, [])
  assert.deepEqual(newSuggestions([topic('a', 'New')], [], { ...prefs, showObjects: false }), [])
})

test('model context is bounded and contains relevant names only', () => {
  const current = entry('meeting', '', '')
  current.segments = [{ text: 'Discuss Project', channel: 'mic', start: 0, end: 100 }]
  const all = entry('note', '', '')
  all.objects = Array.from({ length: 100 }, (_, n) => topic(String(n), 'Project ' + n))
  all.objects.push(topic('unrelated', 'Unrelated'))
  const names = relevantObjectNames([all], current.segments)
  assert.equal(names.length, 60)
  assert.equal(
    names.some((name) => name.title === 'Unrelated'),
    false,
  )
})

test('accepted links survive and explicit rejection leaves old objects intact', () => {
  const current = entry('meeting', '', '')
  current.objects = [topic('old', 'Existing')]
  current.suggestions = [topic('a', 'First', ['b']), topic('b', 'Second', ['a'])]
  const accepted = reviewObjects(current, ['a', 'b'], [current], prefs)
  assert.deepEqual(accepted.objects[1].related, ['b'])
  assert.deepEqual(accepted.objects[2].related, ['a'])
  const rejected = reviewObjects(current, [], [current], prefs)
  assert.deepEqual(rejected.objects, current.objects)
  assert.equal(rejected.suggestions, undefined)
})
