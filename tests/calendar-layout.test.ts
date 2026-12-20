import { test } from 'node:test'
import assert from 'node:assert/strict'
import { calendarLanes } from '../ui/calendar-layout'

test('calendar lanes keep gaps and back-to-back short meetings in one column', () => {
  const items = [
    { start: 10 * 60, end: 10 * 60 + 30 },
    { start: 11 * 60, end: 11 * 60 + 5 },
    { start: 11 * 60 + 5, end: 11 * 60 + 10 },
  ]
  const groups = calendarLanes(items, 0, 1440)
  assert.deepEqual(
    groups.map(({ items }) => items.map(({ column }) => column)),
    [[0], [0], [0]],
  )
})

test('calendar lanes clip at midnight and reuse a column only when its event ends', () => {
  const groups = calendarLanes(
    [
      { start: -30, end: 20 },
      { start: 10, end: 25 },
      { start: 20, end: 1450 },
    ],
    0,
    1440,
  )
  assert.deepEqual(
    groups[0].items.map(({ start, end, column }) => [start, end, column]),
    [
      [0, 20, 0],
      [10, 25, 1],
      [20, 1440, 0],
    ],
  )
})
