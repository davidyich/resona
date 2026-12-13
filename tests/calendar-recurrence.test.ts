import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  calendarOccurrences,
  firstCalendarStart,
  isCalendarEvent,
  type Recurrence,
} from '../desktop/calendar-recurrence'
import type { CalendarEvent } from '../desktop/domain'

const time = (value: string) => +new Date(value)
const rule = (patch: Partial<Recurrence> = {}): Recurrence => ({
  frequency: 'daily',
  interval: 1,
  end: { type: 'never' },
  ...patch,
})
const event = (start: string, end: string, recurrence?: Recurrence): CalendarEvent => ({
  id: 'event',
  title: 'Planning',
  start: time(start),
  end: time(end),
  recurrence,
})
const visible = (event: CalendarEvent, start: string, end: string) =>
  calendarOccurrences([event], new Date(start + 'T00:00'), new Date(end + 'T00:00'))
const keys = (event: CalendarEvent, start: string, end: string) =>
  visible(event, start, end).map((value) => value.series?.day)

test('calendar keeps old standalone events and only expands overlapping days', () => {
  const single = event('2026-03-05T23:30', '2026-03-06T00:30')
  assert(isCalendarEvent(single))
  assert.equal(visible(single, '2026-03-06', '2026-03-07').length, 1)
  assert.equal(visible(single, '2026-03-07', '2026-03-08').length, 0)
  assert.deepEqual(keys({ ...single, recurrence: rule() }, '2026-03-06', '2026-03-07'), [
    '2026-03-05',
    '2026-03-06',
  ])
  const old = event('1700-01-01T10:00', '1700-01-01T11:00', rule())
  assert.deepEqual(keys(old, '2300-01-01', '2300-01-03'), ['2300-01-01', '2300-01-02'])
})

test('weekly intervals count selected weekdays, starting on the first selected day', () => {
  const series = event(
    '2026-03-04T10:00',
    '2026-03-04T11:00',
    rule({
      frequency: 'weekly',
      weekdays: [5, 1],
      interval: 2,
      end: { type: 'count', count: 4 },
    }),
  )
  assert.equal(firstCalendarStart(series), time('2026-03-06T10:00'))
  assert.deepEqual(keys(series, '2026-03-01', '2026-04-04'), [
    '2026-03-06',
    '2026-03-16',
    '2026-03-20',
    '2026-03-30',
  ])
  assert.deepEqual(keys(series, '2026-03-20', '2036-03-22'), ['2026-03-20', '2026-03-30'])
  assert.deepEqual(keys(series, '2036-03-20', '2036-03-22'), [])
})

test('month and year repeats use the last valid date and retain the original date in longer months', () => {
  const monthly = event(
    '2026-01-31T10:00',
    '2026-01-31T11:00',
    rule({
      frequency: 'monthly',
      end: { type: 'date', date: '2026-03-31' },
    }),
  )
  assert.deepEqual(keys(monthly, '2026-01-01', '2026-05-01'), [
    '2026-01-31',
    '2026-02-28',
    '2026-03-31',
  ])
  const yearly = event('2024-02-29T10:00', '2024-02-29T11:00', rule({ frequency: 'yearly' }))
  assert.deepEqual(keys(yearly, '2027-01-01', '2028-04-01'), ['2027-02-28', '2028-02-29'])
})

test('a moved occurrence is found in its new range and deleted instances still count toward the limit', () => {
  const series = event(
    '2026-03-01T10:00',
    '2026-03-01T11:00',
    rule({ end: { type: 'count', count: 3 } }),
  )
  series.exceptions = {
    '2026-03-01': null,
    '2026-03-02': { title: 'Moved', start: time('2026-04-01T12:00'), end: time('2026-04-01T13:00') },
  }
  assert(isCalendarEvent(series))
  assert.deepEqual(keys(series, '2026-03-01', '2026-04-01'), ['2026-03-03'])
  assert.deepEqual(visible(series, '2026-04-01', '2026-04-02'), [
    {
      id: 'event:2026-03-02',
      series: { id: 'event', day: '2026-03-02' },
      ...series.exceptions['2026-03-02'],
    },
  ])
})

test('local times and overnight boundaries survive daylight saving changes', (t) => {
  const zone = process.env.TZ
  process.env.TZ = 'America/New_York'
  t.after(() => {
    if (zone === undefined) delete process.env.TZ
    else process.env.TZ = zone
  })
  const spring = event('2026-03-07T22:00', '2026-03-08T04:00', rule())
  const springStarts = visible(spring, '2026-03-07', '2026-03-10')
  assert.deepEqual(
    springStarts.map(({ start, end }) => [new Date(start).getHours(), new Date(end).getHours()]),
    [
      [22, 4],
      [22, 4],
      [22, 4],
    ],
  )
  assert.equal(springStarts[1].start - springStarts[0].start, 23 * 60 * 60_000)

  const fall = event('2026-10-31T09:30', '2026-10-31T10:30', rule())
  const fallStarts = visible(fall, '2026-10-31', '2026-11-02')
  assert.equal(fallStarts[1].start - fallStarts[0].start, 25 * 60 * 60_000)
  assert.equal(new Date(fallStarts[1].start).getHours(), 9)

  const gap = event('2026-03-07T02:30', '2026-03-07T03:00', rule())
  const [shifted] = visible(gap, '2026-03-08', '2026-03-09')
  assert.equal(shifted.start, time('2026-03-08T03:30'))
  assert.equal(shifted.end, time('2026-03-08T04:00'))
})

test('recurrence validation rejects invalid intervals, weekdays, ends and exception dates', () => {
  const base = event('2026-03-01T10:00', '2026-03-01T11:00')
  assert(!isCalendarEvent({ ...base, recurrence: rule({ interval: 0 }) }))
  assert(!isCalendarEvent({ ...base, recurrence: rule({ frequency: 'weekly', weekdays: [2, 2] }) }))
  assert(!isCalendarEvent({ ...base, recurrence: rule({ end: { type: 'date', date: '2026-02-30' } }) }))
  assert(!isCalendarEvent({ ...base, recurrence: rule(), exceptions: { '2026-00-01': null } }))
})

test('monthly dates are sorted, skip missing dates and count dates across interval months', () => {
  const series = event(
    '2026-01-20T10:00',
    '2026-01-20T11:00',
    rule({
      frequency: 'monthly',
      monthDays: [31, 5, 20],
      interval: 2,
      end: { type: 'count', count: 5 },
    }),
  )
  assert(isCalendarEvent(series))
  assert.deepEqual(keys(series, '2026-01-01', '2027-01-01'), [
    '2026-01-20',
    '2026-01-31',
    '2026-03-05',
    '2026-03-20',
    '2026-03-31',
  ])
  assert.deepEqual(keys(series, '2026-03-20', '2036-01-01'), ['2026-03-20', '2026-03-31'])
  const endOfMonth = event(
    '2026-01-31T10:00',
    '2026-01-31T11:00',
    rule({
      frequency: 'monthly',
      monthDays: [31],
      end: { type: 'count', count: 3 },
    }),
  )
  assert.deepEqual(keys(endOfMonth, '2026-01-01', '2027-01-01'), [
    '2026-01-31',
    '2026-03-31',
    '2026-05-31',
  ])
})

test('monthly weekday positions apply to each chosen weekday, including last and every', () => {
  const series = event(
    '2026-03-04T10:00',
    '2026-03-04T11:00',
    rule({
      frequency: 'monthly',
      weekdays: [3, 1],
      ordinal: 1,
      end: { type: 'date', date: '2026-04-06' },
    }),
  )
  assert(isCalendarEvent(series))
  assert.deepEqual(keys(series, '2026-03-01', '2026-05-01'), ['2026-03-04', '2026-04-01', '2026-04-06'])
  series.recurrence = rule({
    frequency: 'monthly',
    weekdays: [1, 3],
    ordinal: -1,
    end: { type: 'count', count: 3 },
  })
  assert.deepEqual(keys(series, '2026-03-01', '2026-05-01'), ['2026-03-25', '2026-03-30', '2026-04-27'])
  series.recurrence = rule({
    frequency: 'monthly',
    weekdays: [1, 3],
    ordinal: 0,
    end: { type: 'count', count: 4 },
  })
  assert.deepEqual(keys(series, '2026-03-01', '2026-05-01'), [
    '2026-03-04',
    '2026-03-09',
    '2026-03-11',
    '2026-03-16',
  ])
  for (const ordinal of [2, 3, 4] as const) {
    series.recurrence = rule({
      frequency: 'monthly',
      weekdays: [1],
      ordinal,
      end: { type: 'count', count: 1 },
    })
    assert.deepEqual(keys(series, '2026-03-01', '2026-05-01'), [
      `2026-03-${String(ordinal * 7 - 5).padStart(2, '0')}`,
    ])
  }
})

test('monthly first occurrence can be in a later month and respects an inclusive end', () => {
  const series = event(
    '2026-01-31T10:00',
    '2026-01-31T11:00',
    rule({
      frequency: 'monthly',
      interval: 2,
      monthDays: [5],
    }),
  )
  assert.equal(firstCalendarStart(series), time('2026-03-05T10:00'))
  series.recurrence!.end = { type: 'date', date: '2026-03-04' }
  assert.equal(firstCalendarStart(series), undefined)
  series.recurrence!.end = { type: 'date', date: '2026-03-05' }
  assert.equal(firstCalendarStart(series), time('2026-03-05T10:00'))
})

test('monthly overrides retain original date identity and deleted dates consume count', () => {
  const series = event(
    '2026-03-01T10:00',
    '2026-03-01T11:00',
    rule({
      frequency: 'monthly',
      monthDays: [1, 15, 31],
      end: { type: 'count', count: 3 },
    }),
  )
  series.exceptions = {
    '2026-03-01': null,
    '2026-03-15': { title: 'Moved', start: time('2026-04-02T10:00'), end: time('2026-04-02T11:00') },
    '2026-04-01': {
      title: 'Outside count',
      start: time('2026-04-02T10:00'),
      end: time('2026-04-02T11:00'),
    },
  }
  assert.deepEqual(keys(series, '2026-03-01', '2026-04-01'), ['2026-03-31'])
  assert.deepEqual(keys(series, '2026-04-01', '2026-05-01'), ['2026-03-15'])
})

test('monthly validation accepts legacy rules and rejects ambiguous or empty patterns', () => {
  const base = event('2026-03-01T10:00', '2026-03-01T11:00')
  const valid = (patch: Partial<Recurrence>) =>
    isCalendarEvent({ ...base, recurrence: rule({ frequency: 'monthly', ...patch }) })
  assert(valid({}))
  assert(valid({ monthDays: [1, 31] }))
  assert(valid({ weekdays: [0, 6], ordinal: 0 }))
  for (const patch of [
    { monthDays: [] },
    { monthDays: [0] },
    { monthDays: [32] },
    { monthDays: [1, 1] },
    { monthDays: [1.5] },
    { monthDays: [1], weekdays: [1], ordinal: 1 },
    { weekdays: [], ordinal: 1 },
    { weekdays: [1] },
    { ordinal: 1 },
    { weekdays: [1], ordinal: 5 },
    { weekdays: [7], ordinal: 1 },
    { frequency: 'daily', monthDays: [1] },
    { frequency: 'yearly', ordinal: 1 },
  ])
    assert(!valid(patch as Partial<Recurrence>), JSON.stringify(patch))
})
