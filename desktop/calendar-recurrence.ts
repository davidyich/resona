import type { CalendarEvent } from './domain'

export type Recurrence = NonNullable<CalendarEvent['recurrence']>
export type EventFields = Pick<CalendarEvent, 'title' | 'start' | 'end'>
export type CalendarOccurrence = EventFields & {
  id: string
  series?: { id: string; day: string }
}

export const maxInterval = 999
export const maxOccurrences = 9999
const millisecondsPerDay = 86_400_000
const frequencies = ['daily', 'weekly', 'monthly', 'yearly']

function civilDate(year: number, month: number, day: number) {
  const date = new Date(0)
  date.setUTCFullYear(year, month, day)
  return date
}

function civilDay(date: Date) {
  return +civilDate(date.getFullYear(), date.getMonth(), date.getDate()) / millisecondsPerDay
}

function dayDate(day: number) {
  return new Date(day * millisecondsPerDay)
}

function dayKey(day: number) {
  return dayDate(day).toISOString().split('T')[0]
}

function parseDay(value: unknown) {
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return NaN
  const [year, month, day] = value.split('-').map(Number)
  const date = civilDate(year, month - 1, day)
  return year > 0 && date.toISOString().startsWith(value + 'T') ? +date / millisecondsPerDay : NaN
}

function timeOnDay(day: number, clock: Date) {
  const civil = dayDate(day)
  const date = new Date(0)
  date.setFullYear(civil.getUTCFullYear(), civil.getUTCMonth(), civil.getUTCDate())
  date.setHours(clock.getHours(), clock.getMinutes(), clock.getSeconds(), clock.getMilliseconds())
  return +date
}

function integer(value: unknown, min: number, max: number): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= min && value <= max
}

function record(value: unknown): value is Record<string, unknown> {
  return (
    typeof value === 'object' &&
    value !== null &&
    (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null)
  )
}

function validFields(value: Record<string, unknown>): value is Record<string, unknown> & EventFields {
  const { title, start, end } = value
  return (
    typeof title === 'string' &&
    Boolean(title.trim()) &&
    typeof start === 'number' &&
    typeof end === 'number' &&
    Number.isFinite(+new Date(start)) &&
    Number.isFinite(+new Date(end)) &&
    end > start
  )
}

export function isCalendarEvent(value: unknown): value is CalendarEvent {
  if (!record(value) || typeof value.id !== 'string' || !value.id.trim() || !validFields(value))
    return false
  const { recurrence, exceptions } = value
  if (recurrence === undefined) return exceptions === undefined
  if (
    !record(recurrence) ||
    typeof recurrence.frequency !== 'string' ||
    !frequencies.includes(recurrence.frequency) ||
    !integer(recurrence.interval, 1, maxInterval) ||
    !record(recurrence.end)
  )
    return false
  const { frequency, weekdays, monthDays, ordinal, end } = recurrence
  const validList = (value: unknown, min: number, max: number) =>
    Array.isArray(value) &&
    value.length > 0 &&
    value.length <= max - min + 1 &&
    new Set(value).size === value.length &&
    value.every((day) => integer(day, min, max))
  if (frequency === 'weekly') {
    if (!validList(weekdays, 0, 6) || monthDays !== undefined || ordinal !== undefined) return false
  } else if (frequency === 'monthly') {
    if (monthDays !== undefined) {
      if (!validList(monthDays, 1, 31) || weekdays !== undefined || ordinal !== undefined) return false
    } else if (weekdays !== undefined || ordinal !== undefined) {
      if (!validList(weekdays, 0, 6) || !integer(ordinal, -1, 4)) return false
    }
  } else if (weekdays !== undefined || monthDays !== undefined || ordinal !== undefined) return false

  if (
    end.type !== 'never' &&
    !(end.type === 'date' && Number.isFinite(parseDay(end.date))) &&
    !(end.type === 'count' && integer(end.count, 1, maxOccurrences))
  )
    return false

  return (
    exceptions === undefined ||
    (record(exceptions) &&
      Object.entries(exceptions).every(
        ([day, edit]) =>
          Number.isFinite(parseDay(day)) && (edit === null || (record(edit) && validFields(edit))),
      ))
  )
}

// Day numbers count local calendar dates. Adding elapsed 24-hour periods would shift
// the hour of an occurrence when the local clock changes for daylight saving.
function* scheduledDays(rule: Recurrence, seed: number, first: number, last: number) {
  const count = rule.end.type === 'count' ? rule.end.count : Infinity
  const until = rule.end.type === 'date' ? Math.min(last, parseDay(rule.end.date)) : last
  if (Math.max(seed, first) > until) return

  if (rule.frequency === 'daily') {
    for (let index = Math.max(0, Math.ceil((first - seed) / rule.interval)); index < count; index++) {
      const day = seed + index * rule.interval
      if (day > until) break
      yield day
    }
    return
  }

  const date = dayDate(seed)
  if (rule.frequency === 'weekly') {
    const mondayIndex = (day: number) => (day + 6) % 7
    const monday = seed - mondayIndex(date.getUTCDay())
    const weekdays = rule.weekdays!.map(mondayIndex).sort((a, b) => a - b)
    const initial = weekdays.filter((offset) => monday + offset >= seed)
    const stride = rule.interval * 7
    for (let week = Math.max(0, Math.floor((first - monday) / stride)); ; week++) {
      const start = monday + week * stride
      if (start > until) break
      const offsets = week === 0 ? initial : weekdays
      const prior = week === 0 ? 0 : initial.length + (week - 1) * weekdays.length
      for (let index = 0; index < offsets.length; index++) {
        const day = start + offsets[index]
        if (prior + index >= count || day > until) return
        if (day >= first) yield day
      }
    }
    return
  }

  const monthOf = (date: Date) => date.getUTCFullYear() * 12 + date.getUTCMonth()
  const stride = rule.interval * (rule.frequency === 'yearly' ? 12 : 1)
  const firstMonth = monthOf(date)
  const originalDay = date.getUTCDate()
  const customMonthly = rule.frequency === 'monthly' && (rule.monthDays || rule.weekdays)
  // Multi-date months contribute several occurrences; count applies to dates, not months.
  // Counted rules must enumerate prior months so a distant query cannot reset the limit.
  const firstIndex =
    customMonthly && count !== Infinity
      ? 0
      : Math.max(0, Math.floor((monthOf(dayDate(first)) - firstMonth) / stride))
  let emitted = 0
  for (let index = firstIndex; customMonthly || index < count; index++) {
    const month = firstMonth + index * stride
    const year = Math.floor(month / 12)
    const monthIndex = month - year * 12
    const monthStart = +civilDate(year, monthIndex, 1) / millisecondsPerDay
    if (monthStart > until || !Number.isFinite(monthStart)) break
    const monthEnd = civilDate(year, monthIndex + 1, 0).getUTCDate()
    let dates: number[]
    if (customMonthly && rule.monthDays) {
      dates = rule.monthDays.filter((day) => day <= monthEnd)
    } else if (customMonthly && rule.weekdays) {
      dates = Array.from({ length: monthEnd }, (_, index) => index + 1).filter((day) => {
        if (!rule.weekdays!.includes(dayDate(monthStart + day - 1).getUTCDay())) return false
        return (
          rule.ordinal === 0 ||
          (rule.ordinal === -1 ? day + 7 > monthEnd : Math.ceil(day / 7) === rule.ordinal)
        )
      })
    } else dates = [Math.min(originalDay, monthEnd)]
    for (const date of dates.sort((a, b) => a - b)) {
      const day = monthStart + date - 1
      if (day < seed) continue
      if (day > until || (customMonthly && emitted >= count)) return
      emitted++
      if (day >= first) yield day
    }
  }
}

export function firstCalendarStart(event: CalendarEvent) {
  const { start, recurrence } = event
  if (!recurrence) return start
  const clock = new Date(start)
  const seed = civilDay(clock)
  const day = scheduledDays(recurrence, seed, seed, seed + recurrence.interval * 366 + 366).next().value
  return day === undefined ? undefined : day === seed ? start : timeOnDay(day, clock)
}

export function calendarOccurrences(events: CalendarEvent[], from: Date, to: Date) {
  const result: CalendarOccurrence[] = []
  if (!(+from < +to)) return result
  const intersects = ({ start, end }: EventFields) => start < +to && end > +from

  for (const event of events) {
    const { id, title, start, end, recurrence, exceptions } = event
    if (!recurrence) {
      if (intersects(event)) result.push({ id, title, start, end })
      continue
    }

    const startClock = new Date(start)
    const endClock = new Date(end)
    const seed = civilDay(startClock)
    const daySpan = civilDay(endClock) - seed
    const first = civilDay(from) - daySpan - 1
    const last = civilDay(new Date(+to - 1))
    const add = (day: string, fields: EventFields) =>
      result.push({ ...fields, id: `${id}:${day}`, series: { id, day } })

    for (const day of scheduledDays(recurrence, seed, first, last)) {
      const key = dayKey(day)
      if (exceptions && Object.hasOwn(exceptions, key)) continue
      const occurrenceStart = day === seed ? start : timeOnDay(day, startClock)
      // Some timezone changes omit an entire date. Do not duplicate the next day's event.
      if (civilDay(new Date(occurrenceStart)) !== day) continue
      const wallEnd = day === seed ? end : timeOnDay(day + daySpan, endClock)
      const occurrenceEnd = wallEnd > occurrenceStart ? wallEnd : occurrenceStart + end - start
      const fields = { title, start: occurrenceStart, end: occurrenceEnd }
      if (intersects(fields)) add(key, fields)
    }

    // An override can have been moved into the visible window from any other date.
    for (const [key, edit] of Object.entries(exceptions ?? {})) {
      if (!edit || !intersects(edit)) continue
      const day = parseDay(key)
      if (scheduledDays(recurrence, seed, day, day).next().value === day) add(key, edit)
    }
  }
  return result
}
