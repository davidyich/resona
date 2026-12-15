import { test } from 'node:test'
import assert from 'node:assert/strict'
import { entry, type Entry, type Snapshot } from '../desktop/domain'
import { LibraryUpdates, mergeChanges } from '../desktop/library-updates'

test('Library updates omit unchanged transcripts and recover after dropped updates or hidden windows', () => {
  const send = new LibraryUpdates()
  const snapshot = (revision: number, entries: Entry[], media: string[] = []) =>
    ({ entries, media, revision }) as Snapshot
  const a = entry('meeting', 'A', 'Импорт')
  a.segments = [{ start: 0, end: 800, channel: 'system', text: 'a'.repeat(10000) }]
  const b = entry('note', 'B', '')
  const c = entry('note', 'C', '')
  const initial = snapshot(1, [a, b, c])
  assert.equal(send.next(initial), initial)
  const next = snapshot(2, [{ ...c, title: 'New' }, a], [a.id])
  const changes = send.next(next)
  assert('changed' in changes)
  assert.deepEqual(changes.changed, [next.entries[0]])
  assert(!JSON.stringify(changes).includes(a.segments[0].text))
  assert.deepEqual(mergeChanges(initial, structuredClone(changes)), next)
  const later = send.next(snapshot(3, next.entries, [c.id]))
  assert('changed' in later)
  assert.equal(mergeChanges(initial, later), undefined)
  assert.equal(mergeChanges(undefined, later), undefined)
  assert.deepEqual(mergeChanges(next, later)?.media, [c.id])
  assert.equal(send.next(next, true), next)
})
