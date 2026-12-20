import { test } from 'node:test'
import assert from 'node:assert/strict'
import { defaults, entry } from '../desktop/domain'
import { matchMentions, mentionOptions } from '../ui/assistant-mentions'

test('mentions find dates, titles and aliases while excluding unavailable and already selected sources', () => {
  const item = entry('meeting', 'Выпуск приложения', '')
  item.createdAt = +new Date(2026, 11, 16, 15, 0)
  item.status = 'ready'
  item.objects = [{ id: 'p', title: 'Артём', aliases: ['Тёма'], type: 'person', at: 0 }]
  const hidden = entry('dictation', 'hidden', '')
  hidden.status = 'ready'
  const entries = [item, hidden, entry('meeting', 'draft', '')]
  const prefs = { ...defaults, uiLanguage: 'ru' as const, showObjects: true, showDictations: false }
  const options = mentionOptions({ entries, prefs })
  assert.equal(options.length, 2)
  assert.equal(matchMentions(options, [], 'выпуск')[0].entryId, item.id)
  assert.equal(matchMentions(options, [], 'тема')[0].topicId, 'p')
  for (const date of ['16.12.2026', '2026-12-16', '16 декабря']) {
    const result = matchMentions(options, [{ entryId: item.id }], date)
    assert.equal(result.length, 1)
    assert.equal(result[0].topicId, 'p')
  }
  assert.equal(mentionOptions({ entries, prefs: { ...prefs, showObjects: false } }).length, 1)
})

test('dictations and their objects never appear even when dictations are visible', () => {
  const item = entry('dictation', 'Voice', '')
  item.status = 'ready'
  item.objects = [{ id: 'p', title: 'Person', type: 'person', at: 0 }]
  assert.deepEqual(
    mentionOptions({
      entries: [item],
      prefs: { ...defaults, showDictations: true, showObjects: true },
    }),
    [],
  )
})

test('summary mentions retain the recording ID and have their own presentation type', () => {
  const summary = { ...entry('note', 'Recap', ''), status: 'ready' as const, dayKey: '2026-12-17' }
  const [row] = mentionOptions({ entries: [summary], prefs: defaults })
  assert.equal(row.entryId, summary.id)
  assert.equal(row.kind, 'summary')
})

test('mention day keys use local calendar dates and preserve result order', () => {
  const first = entry('meeting', 'Same', '')
  const second = entry('meeting', 'Same', '')
  first.status = second.status = 'ready'
  first.createdAt = +new Date(2026, 11, 16, 23, 30)
  second.createdAt = +new Date(2026, 11, 17, 0, 30)
  const rows = matchMentions(mentionOptions({ entries: [first, second], prefs: defaults }), [], 'same')
  assert.deepEqual(
    rows.map((row) => [row.entryId, row.dayKey]),
    [
      [first.id, '2026-12-16'],
      [second.id, '2026-12-17'],
    ],
  )
})
