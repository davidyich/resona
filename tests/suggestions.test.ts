import { test } from 'node:test'
import assert from 'node:assert/strict'
import { defaults, entry, type Topic } from '../desktop/domain'
import { objectIndex, validRecordingLinks } from '../desktop/objects'
import {
  applySuggestions,
  newSuggestions,
  nameIndex,
  linkObject,
  reviewObjects,
} from '../desktop/suggestions'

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
  const result = reviewObjects(current, ['a', 'b'], ['c'], [current, elsewhere], prefs)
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
  assert.deepEqual(reviewObjects(current, ['a'], [], [], prefs).objects, [])
  assert.deepEqual(newSuggestions([topic('a', 'New')], [], { ...prefs, showObjects: false }), [])
})

test('model context is bounded and contains relevant names only', () => {
  const current = entry('meeting', '', '')
  current.segments = [{ text: 'Discuss Project', channel: 'mic', start: 0, end: 100 }]
  const all = entry('note', '', '')
  all.objects = Array.from({ length: 100 }, (_, n) => topic(String(n), 'Project ' + n))
  all.objects.push(topic('unrelated', 'Unrelated'))
  const names = nameIndex([all])(current.segments)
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
  const accepted = reviewObjects(current, ['a', 'b'], [], [current], prefs)
  assert.deepEqual(accepted.objects[1].related, ['b'])
  assert.deepEqual(accepted.objects[2].related, ['a'])
  const rejected = reviewObjects(current, [], ['a', 'b'], [current], prefs)
  assert.deepEqual(rejected.objects, current.objects)
  assert.equal(rejected.suggestions, undefined)
})

test('batch review keeps links to pending suggestions without publishing dangling links', () => {
  const meeting = entry('meeting', 'Planning', '')
  meeting.suggestions = [topic('a', 'One', ['b', 'c']), topic('b', 'Two'), topic('c', 'Three', ['b'])]
  const first = reviewObjects(meeting, ['a'], [], [meeting], prefs)
  assert.deepEqual(first.objects[0].related, [])
  assert.deepEqual(
    first.suggestions?.map((t) => t.id),
    ['b', 'c'],
  )
  const second = reviewObjects(first, [], ['c'], [first], prefs)
  assert.deepEqual(
    second.suggestions?.map((t) => t.id),
    ['b'],
  )
  const last = reviewObjects(second, ['b'], [], [second], prefs)
  assert.equal(last.suggestions, undefined)
  assert.deepEqual(last.objects[1].related, ['a'])
  assert.deepEqual(
    last.objects.map((t) => t.id),
    ['a', 'b'],
  )
})

test('task-only review keeps disabled object proposals for later', () => {
  const meeting = entry('meeting', '', '')
  meeting.suggestions = [topic('a', 'One'), { ...topic('b', 'Two'), type: 'task' }]
  const reviewed = reviewObjects(meeting, ['b'], ['a'], [meeting], { ...prefs, showObjects: false })
  assert.deepEqual(
    reviewed.suggestions?.map((t) => t.id),
    ['a'],
  )
  assert.deepEqual(
    reviewed.objects.map((t) => t.id),
    ['b'],
  )
})

test('A matching alias adds a source, retains evidence and resolves later edits without copies', () => {
  const library = entry('note', 'Atlas', '')
  library.objectRecord = true
  const project = { ...topic('atlas', 'Atlas'), aliases: ['PROJECT A'], description: 'Original text' }
  library.objects = [project]
  const meeting = entry('meeting', 'Review', '')
  const evidence = [{ at: 123, channel: 'mic' as const, quote: 'Status of Project A' }]
  const candidates = [
    { ...topic('alias', ' Project   Ａ ', ['new']), evidence, channel: 'mic' as const, at: 123 },
    { ...topic('title', 'atlas'), noteQuote: 'Call about Atlas' },
    { ...topic('new', 'Design', ['title']), type: 'term' as const },
  ]
  meeting.suggestions = newSuggestions(candidates, [meeting, library], prefs, meeting)
  assert.deepEqual(
    meeting.suggestions.map((t) => [t.title, t.existingId]),
    [
      ['Atlas', 'atlas'],
      ['Design', undefined],
    ],
  )
  const first = reviewObjects(meeting, ['alias'], [], [meeting, library], prefs)
  assert.equal(first.objects.length, 0)
  assert.deepEqual(first.objectLinks?.[0].evidence, evidence)
  assert.equal(first.objectLinks?.[0].noteQuote, 'Call about Atlas')
  assert.deepEqual(first.suggestions?.[0].related, ['atlas'])
  const saved = reviewObjects(first, ['new'], [], [first, library], prefs)
  assert.deepEqual(saved.objects[0].related, ['atlas'])
  assert.deepEqual(newSuggestions(candidates, [saved, library], prefs, saved), [])
  const renamed = { ...library, objects: [{ ...project, title: 'Atlas II' }] }
  const index = objectIndex([saved, renamed])
  assert.equal(index.occurrences.length, 2)
  const group = index.groups.get(index.byId.get('atlas')!)!
  assert.equal(group.primary.topic.title, 'Atlas II')
  assert.equal(group.occurrences.find((item) => item.reference)?.entry.id, meeting.id)
  assert.equal(group.links.size, 1)
  assert.equal(project.description, 'Original text')
  assert.equal(objectIndex([saved]).groups.size, 1)
  const unlinked = linkObject(saved, 'atlas', false, [saved, renamed], prefs)
  assert.ok(unlinked)
  assert.equal(unlinked.objectLinks, undefined)
  assert.equal(
    objectIndex([{ ...saved, ...unlinked }, renamed]).groups.get(group.key)?.occurrences.length,
    1,
  )
})

test('Ambiguous aliases, stale IDs, other types, hidden objects and duplicate tasks stay separate', () => {
  const e = entry('meeting', 'Meeting', '')
  const library = entry('note', 'Library', '')
  library.objects = [
    { ...topic('a', 'North'), aliases: ['Common'] },
    { ...topic('b', 'South'), aliases: ['Common'] },
    { ...topic('task', 'Ship'), type: 'task' },
  ]
  const incoming = [
    { ...topic('1', 'Common'), noteQuote: 'Common' },
    { ...topic('2', 'North'), noteQuote: 'North', type: 'person' as const },
    { ...topic('3', 'Ship'), noteQuote: 'Ship', type: 'task' as const },
    { ...topic('4', 'North'), noteQuote: 'North', existingId: 'removed' },
  ]
  assert.deepEqual(
    newSuggestions(incoming, [library], prefs, e).map((t) => t.id),
    ['2'],
  )
  assert.equal(linkObject(e, 'a', true, [e, library], { ...prefs, showObjects: false }), undefined)
  const manual = { ...e, ...linkObject(e, 'a', true, [e, library], prefs) }
  assert.equal(manual.objectLinks?.[0].topicId, 'a')
  assert.equal(linkObject(manual, 'a', true, [manual, library], prefs), undefined)
  assert.equal(manual.objects.length, 0)
  assert.equal(validRecordingLinks(manual.objectLinks!), true)
  assert.equal(validRecordingLinks([...manual.objectLinks!, ...manual.objectLinks!]), false)
})

test('Approval rechecks a newly added custom object and automatic linking uses the same storage', () => {
  const e = entry('meeting', 'Design', '')
  const library = entry('note', 'Team', '')
  const item: Topic = { id: 'item', title: 'Daily', type: 'custom', customType: 'Team', at: 0 }
  const candidate = { ...item, id: 'suggestion', customType: 'team', noteQuote: 'Daily' }
  e.suggestions = newSuggestions([candidate], [e], prefs, e)
  library.objects = [item]
  const reviewed = reviewObjects(e, ['suggestion'], [], [e, library], prefs)
  assert.equal(reviewed.objects.length, 0)
  assert.equal(reviewed.objectLinks?.[0].topicId, item.id)
  const automatic = newSuggestions([candidate], [library, e], { ...prefs, objectMode: 'automatic' }, e)
  assert.deepEqual(applySuggestions(e, automatic, []).objectLinks, reviewed.objectLinks)
  assert.deepEqual(
    newSuggestions([candidate], [library, e], { ...prefs, excludedAnalysisTypes: ['custom:team'] }, e),
    [],
  )
  assert.equal(
    reviewObjects({ ...e, suggestions: automatic }, ['suggestion'], [], [e], prefs).objectLinks,
    undefined,
  )
})
