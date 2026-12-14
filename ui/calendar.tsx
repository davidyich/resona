import { Spinner } from './spinner'
import { t, locale, uiLanguage } from '../desktop/i18n'
import { useTasks, CalendarTasks, taskId, taskEnd, taskDragType, startTaskDrag } from './tasks'
import type { TopicOccurrence } from '../desktop/objects'
import { ActionMenu, Select, Segments } from './controls'
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type DragEvent,
} from 'react'
import {
  AudioLines,
  CircleCheck,
  ListTodo,
  Square,
  ChevronLeft,
  ChevronRight,
  FilePlus2,
  FileText,
  Plus,
  RefreshCw,
  Repeat2,
  Sparkles,
} from 'lucide-react'
import type { CalendarEvent, Entry, Snapshot } from '../desktop/domain'
import { calendarOccurrences, type CalendarOccurrence } from '../desktop/calendar-recurrence'
import { EventEditor } from './calendar-event-editor'
import { IconButton, call, providers, stamp } from './common'
import './calendar.css'

const shortDate = (date: Date) => date.toLocaleDateString(locale(), { day: 'numeric', month: 'long' })
const fullDate = (date: Date) => date.toLocaleDateString(locale(), { dateStyle: 'full' })
const weekdayShort = (monday: Date, index: number) =>
  localDate(monday, index)
    .toLocaleDateString(locale(), { weekday: 'short' })
    .replace(/^./, (letter) => letter.toLocaleUpperCase(locale()))

function localDate(date: Date, offset = 0) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + offset)
}

function dayKey(date: Date) {
  return [String(date.getFullYear()).padStart(4, '0'), date.getMonth() + 1, date.getDate()]
    .map((part) => String(part).padStart(2, '0'))
    .join('-')
}

function shiftMonth(date: Date, change: number) {
  const end = new Date(date.getFullYear(), date.getMonth() + change + 1, 0).getDate()
  return new Date(date.getFullYear(), date.getMonth() + change, Math.min(date.getDate(), end))
}

type CalendarItem = CalendarOccurrence &
  ({ kind: 'event' } | { kind: 'meeting'; entry: Entry } | { kind: 'task'; task: TopicOccurrence })

function meetingItem(entry: Entry): CalendarItem & { kind: 'meeting' } {
  const end = Number.isFinite(entry.endedAt)
    ? entry.endedAt!
    : entry.createdAt + (Number.isFinite(entry.duration) ? entry.duration : 0)
  return {
    id: entry.id,
    title: entry.title.trim() || t('Встреча', 'Meeting'),
    start: entry.createdAt,
    end: Math.max(entry.createdAt, end),
    kind: 'meeting',
    entry,
  }
}

function onDay({ start, end }: CalendarOccurrence, day: Date) {
  const first = +localDate(day)
  return start < +localDate(day, 1) && (end > first || (start === end && start === first))
}

function startOfWeek(date: Date) {
  return localDate(date, -((date.getDay() + 6) % 7))
}

function periodTitle(day: Date, view: 'day' | 'week') {
  const thisYear = new Date().getFullYear()
  const dateLabel = (date: Date) => {
    const year = date.getFullYear()
    return year === thisYear
      ? shortDate(date)
      : date.toLocaleDateString(locale(), { day: 'numeric', month: 'long', year: 'numeric' })
  }
  if (view === 'day') return dateLabel(day)
  const monday = startOfWeek(day)
  const sunday = localDate(monday, 6)
  if (monday.getMonth() !== sunday.getMonth())
    return new Intl.DateTimeFormat(locale(), {
      day: 'numeric',
      month: 'short',
      year:
        monday.getFullYear() === thisYear && sunday.getFullYear() === thisYear ? undefined : 'numeric',
    }).formatRange(monday, sunday)
  if (uiLanguage() === 'en') {
    const month = monday.toLocaleDateString(locale(), { month: 'long' })
    const year = monday.getFullYear() === thisYear ? '' : `, ${monday.getFullYear()}`
    return `${month} ${monday.getDate()}–${sunday.getDate()}${year}`
  }
  return `${monday.getDate()}–${dateLabel(sunday)}`
}

function shortPeriod(day: Date, view: 'day' | 'week') {
  const format = (date: Date) => date.toLocaleDateString(locale(), { day: 'numeric', month: 'numeric' })
  if (view === 'day') return format(day)
  const monday = startOfWeek(day)
  const sunday = localDate(monday, 6)
  if (monday.getMonth() === sunday.getMonth()) {
    const month = String(monday.getMonth() + 1)
    if (uiLanguage() === 'en') return `${month}/${monday.getDate()}–${sunday.getDate()}`
    return `${monday.getDate()}–${sunday.getDate()}.${month.padStart(2, '0')}`
  }
  return `${format(monday)}–${format(sunday)}`
}

function MonthPicker({
  day,
  today,
  items,
  events,
  select,
  choose,
}: {
  day: Date
  today: Date
  items: CalendarItem[]
  events: CalendarEvent[]
  select: (date: Date) => void
  choose: (date: Date) => void
}) {
  const grid = useRef<HTMLDivElement>(null)
  const focusDay = useRef(true)
  const active = dayKey(day)
  const monthStart = new Date(day.getFullYear(), day.getMonth(), 1)
  const gridStart = localDate(monthStart, -((monthStart.getDay() + 6) % 7))
  const days = Array.from({ length: 42 }, (_, index) => localDate(gridStart, index))
  const occurrences = calendarOccurrences(events, gridStart, localDate(gridStart, days.length))
  useEffect(() => {
    if (focusDay.current) {
      focusDay.current = false
      grid.current?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus()
    }
  }, [active])

  function navigate(event: KeyboardEvent<HTMLButtonElement>, date: Date) {
    const offsets: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }
    const offset = offsets[event.key]
    let next: Date
    if (offset !== undefined) next = localDate(date, offset)
    else if (event.key === 'PageUp' || event.key === 'PageDown')
      next = shiftMonth(date, event.key === 'PageUp' ? -1 : 1)
    else if (event.key === 'Home') next = localDate(date, -((date.getDay() + 6) % 7))
    else if (event.key === 'End') next = localDate(date, 6 - ((date.getDay() + 6) % 7))
    else return
    event.preventDefault()
    if (dayKey(next) === active) return
    focusDay.current = true
    select(next)
  }

  return (
    <section className="calendar-month" aria-label={t('Выбор даты', 'Choose date')}>
      <div className="calendar-month-heading">
        <Select
          aria-label={t('Месяц', 'Month')}
          value={day.getMonth()}
          onChange={(event) => select(shiftMonth(day, Number(event.target.value) - day.getMonth()))}
        >
          {Array.from({ length: 12 }, (_, i) => (
            <option key={i} value={i}>
              {new Date(2024, i, 1).toLocaleDateString(locale(), { month: 'long' })}
            </option>
          ))}
        </Select>
        <Select
          aria-label={t('Год', 'Year')}
          value={day.getFullYear()}
          onChange={(event) =>
            select(shiftMonth(day, (Number(event.target.value) - day.getFullYear()) * 12))
          }
        >
          {Array.from({ length: 21 }, (_, i) => day.getFullYear() + i - 10).map((year) => (
            <option key={year} value={year}>
              {year}
            </option>
          ))}
        </Select>
      </div>
      <div className="calendar-days" ref={grid}>
        {Array.from({ length: 7 }, (_, index) => weekdayShort(gridStart, index)).map((label) => (
          <span className="calendar-weekday" aria-hidden="true" key={label}>
            {label}
          </span>
        ))}
        {days.map((date) => {
          const key = dayKey(date)
          const occupied =
            items.some((item) => onDay(item, date)) || occurrences.some((item) => onDay(item, date))
          const isSelected = key === active
          return (
            <button
              type="button"
              className="calendar-day"
              key={key}
              data-outside={date.getMonth() !== day.getMonth() || undefined}
              data-occupied={occupied || undefined}
              tabIndex={isSelected ? 0 : -1}
              aria-pressed={isSelected}
              aria-current={key === dayKey(today) ? 'date' : undefined}
              aria-label={
                fullDate(date) +
                (occupied
                  ? t(', есть записи, события или задачи', ', has recordings, events or tasks')
                  : '')
              }
              onClick={() => choose(date)}
              onKeyDown={(event) => navigate(event, date)}
            >
              {date.getDate()}
            </button>
          )
        })}
      </div>
    </section>
  )
}

const hours = Array.from({ length: 25 }, (_, hour) => hour)
const hourHeight = 64
const minuteHeight = hourHeight / 60
const minCardHeight = 36

function dayMinute(time: number, day: Date) {
  if (time <= +localDate(day)) return 0
  if (time >= +localDate(day, 1)) return 1440
  const local = new Date(time)
  return local.getHours() * 60 + local.getMinutes() + local.getSeconds() / 60
}

function visibleTime(time: number, day: Date) {
  if (time <= +localDate(day)) return '00:00'
  if (time >= +localDate(day, 1)) return '24:00'
  return stamp(time)
}

type PositionedItem = {
  item: CalendarItem
  top: number
  height: number
  column: number
}

function layoutDay(items: CalendarItem[], day: Date) {
  const positions = items
    .map((item) => {
      const top = dayMinute(item.start, day) * minuteHeight
      const height = Math.max(minCardHeight, dayMinute(item.end, day) * minuteHeight - top - 2)
      return { item, top, height }
    })
    .sort((a, b) => a.top - b.top || b.height - a.height)
  const blocks: { ends: number[]; items: PositionedItem[] }[] = []
  let blockEnd = 0
  for (const { item, top, height } of positions) {
    if (!blocks.length || top >= blockEnd) {
      blocks.push({ ends: [], items: [] })
      blockEnd = top
    }
    const block = blocks.at(-1)!
    let column = block.ends.findIndex((end) => end <= top)
    if (column < 0) column = block.ends.length
    block.ends[column] = top + height + 2
    blockEnd = Math.max(blockEnd, block.ends[column])
    block.items.push({ item, top, height, column })
  }
  return blocks
}

function CalendarGrid({
  day,
  items,
  view,
  reset,
  select,
  open,
  edit,
  model,
}: {
  model: ReturnType<typeof useTasks>
  day: Date
  items: CalendarItem[]
  view: 'day' | 'week'
  reset: number
  select: (day: Date) => void
  open: (id: string) => void
  edit: (event: CalendarOccurrence) => void
}) {
  const viewport = useRef<HTMLDivElement>(null)
  const [preview, setPreview] = useState<{ day: string; minutes: number }>()
  function dragMinutes(e: DragEvent<HTMLElement>) {
    const y = e.clientY - e.currentTarget.getBoundingClientRect().top
    return Math.max(0, Math.min(1425, Math.round(y / minuteHeight / 15) * 15))
  }
  function drop(e: DragEvent<HTMLElement>, date: Date) {
    if (!e.dataTransfer.types.includes(taskDragType)) return
    e.preventDefault()
    setPreview(undefined)
    const id = e.dataTransfer.getData(taskDragType)
    const task = model.tasks.find((item) => taskId(item) === id)
    const target = localDate(date)
    const minutes = dragMinutes(e)
    target.setMinutes(minutes)
    if (task && target.getHours() * 60 + target.getMinutes() === minutes)
      void model.change(task, { scheduledAt: +target })
  }
  useEffect(() => {
    const clear = () => setPreview(undefined)
    window.addEventListener('dragend', clear)
    return () => window.removeEventListener('dragend', clear)
  }, [])
  const [now, setNow] = useState(Date.now)
  const todayKey = dayKey(new Date(now))
  const first = view === 'week' ? startOfWeek(day) : day
  const days = Array.from({ length: view === 'week' ? 7 : 1 }, (_, index) => localDate(first, index))
  const groups = days.map((date) => items.filter((item) => onDay(item, date)))
  const selected = Math.max(
    0,
    days.findIndex((date) => dayKey(date) === dayKey(day)),
  )
  const activeItems = groups[selected]
  const firstKey = dayKey(first)
  const selectedKey = dayKey(day)

  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000)
    return () => window.clearInterval(timer)
  }, [])

  const initialScroll = useRef(true)
  useLayoutEffect(() => {
    const element = viewport.current
    if (!element) return
    const target = activeItems.find((item) => item.kind === 'task' && item.start === +day)
    const today = days.some((date) => dayKey(date) === dayKey(new Date()))
    const openingToday = initialScroll.current && today && !target
    initialScroll.current = false
    const nearest = openingToday
      ? undefined
      : (target ?? activeItems[0] ?? groups.find((group) => group.length)?.[0])
    const date =
      nearest && !onDay(nearest, day) ? (days.find((shown) => onDay(nearest, shown)) ?? day) : day
    const minute = nearest
      ? dayMinute(nearest.start, date)
      : today
        ? dayMinute(Date.now(), new Date())
        : 480
    element.scrollTop = Math.max(0, (minute / 60) * hourHeight - 48)
  }, [firstKey, view, reset])

  useLayoutEffect(() => {
    const container = viewport.current
    const column = container?.querySelector<HTMLElement>('[data-cal-selected]')
    if (!container || !column || view !== 'week') return
    const revealSelected = () => {
      const { left, right } = column.getBoundingClientRect()
      const viewportBounds = container.getBoundingClientRect()
      const gutter =
        container.querySelector('.calendar-grid-corner')?.getBoundingClientRect().width ?? 0
      if (left < viewportBounds.left + gutter)
        container.scrollLeft -= viewportBounds.left + gutter - left
      else if (right > viewportBounds.right) container.scrollLeft += right - viewportBounds.right
    }
    revealSelected()
    const observer = new ResizeObserver(revealSelected)
    observer.observe(container)
    return () => observer.disconnect()
  }, [firstKey, selectedKey, view])

  return (
    <div
      className="calendar-grid-scroll"
      data-view={view}
      aria-label={
        view === 'week'
          ? t('Календарь на неделю', 'Weekly calendar')
          : t('Календарь на день', 'Daily calendar')
      }
      role="region"
      tabIndex={0}
      ref={viewport}
    >
      <div
        className="calendar-grid-inner"
        style={{ '--calendar-hour': `${hourHeight}px` } as CSSProperties}
      >
        {view === 'week' && (
          <div className="calendar-grid-header">
            <span className="calendar-grid-corner" />
            {days.map((date, index) => {
              const key = dayKey(date)
              return (
                <button
                  type="button"
                  className="calendar-grid-day"
                  key={key}
                  aria-label={fullDate(date)}
                  aria-current={key === todayKey ? 'date' : undefined}
                  aria-pressed={key === selectedKey}
                  data-cal-selected={key === selectedKey || undefined}
                  onClick={() => select(date)}
                >
                  <span>{weekdayShort(first, index)}</span>
                  <span className="calendar-grid-number">{date.getDate()}</span>
                </button>
              )
            })}
          </div>
        )}
        <div className="calendar-grid-body">
          <div className="calendar-axis" aria-hidden="true">
            {hours.map((hour) => (
              <span style={{ top: hour * hourHeight }} key={hour}>
                {String(hour).padStart(2, '0')}:00
              </span>
            ))}
          </div>
          {days.map((date, index) => {
            const key = dayKey(date)
            const isToday = key === todayKey
            return (
              <section
                className="calendar-grid-column"
                key={key}
                aria-label={fullDate(date)}
                data-today={isToday || undefined}
                onDragOver={(e) => {
                  if (!e.dataTransfer.types.includes(taskDragType)) return
                  e.preventDefault()
                  e.dataTransfer.dropEffect = 'move'
                  const minutes = dragMinutes(e)
                  setPreview((prev) =>
                    prev?.minutes === minutes && prev.day === key ? prev : { minutes, day: key },
                  )
                }}
                onDragLeave={(e) => {
                  if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setPreview(undefined)
                }}
                onDrop={(e) => drop(e, date)}
              >
                {preview?.day === key && (
                  <span className="task-slot-preview" style={{ top: preview.minutes * minuteHeight }}>
                    {String(Math.floor(preview.minutes / 60)).padStart(2, '0')}:
                    {String(preview.minutes % 60).padStart(2, '0')}
                  </span>
                )}
                {isToday && (
                  <span
                    className="calendar-now"
                    style={{ top: dayMinute(now, date) * minuteHeight }}
                    aria-hidden="true"
                  />
                )}
                {layoutDay(groups[index], date).flatMap(({ ends, items: block }) =>
                  block.map(({ item, top, height, column }) => {
                    const paired =
                      view === 'week' &&
                      ends.length === 2 &&
                      block.length === 2 &&
                      block[0].item.kind !== block[1].item.kind &&
                      block.some((v) => v.item.kind === 'meeting')
                    const recorded = item.kind === 'meeting'
                    const start = visibleTime(item.start, date)
                    const end = visibleTime(item.end, date)
                    const range = start === end ? start : `${start}–${end}`
                    const kind =
                      item.kind === 'task'
                        ? item.task.topic.done
                          ? t('Выполненная задача', 'Completed task')
                          : t('Задача', 'Task')
                        : recorded
                          ? t('Запись встречи', 'Meeting recording')
                          : item.series
                            ? t('Повторяющееся событие', 'Recurring event')
                            : t('Событие', 'Event')
                    const label = `${kind}: ${item.title}, ${range}`
                    return (
                      <div
                        className="calendar-event-slot"
                        key={`${item.kind}-${item.id}`}
                        data-tall={height >= 54 || undefined}
                        data-rail={(paired && recorded) || undefined}
                        style={{
                          top,
                          height,
                          left: paired ? (recorded ? '0' : '25px') : `${(column * 100) / ends.length}%`,
                          width: paired
                            ? recorded
                              ? '25px'
                              : 'calc(100% - 25px)'
                            : `${100 / ends.length}%`,
                        }}
                      >
                        <button
                          className="calendar-event"
                          type="button"
                          data-kind={item.kind}
                          data-completed={(item.kind === 'task' && item.task.topic.done) || undefined}
                          draggable={item.kind === 'task' && !model.locked(item.task)}
                          onDragStart={(e) => {
                            if (item.kind === 'task') startTaskDrag(e, item.task)
                          }}
                          aria-label={label}
                          data-hint={label}
                          onClick={() =>
                            item.kind === 'meeting'
                              ? open(item.id)
                              : item.kind === 'task'
                                ? model.edit(item.task)
                                : edit(item)
                          }
                        >
                          <span className="calendar-event-title">
                            {item.kind === 'task' &&
                              (item.task.topic.done ? <CircleCheck size={13} /> : <Square size={12} />)}
                            {recorded && <AudioLines size={13} aria-hidden="true" />}
                            {item.series && <Repeat2 size={12} aria-hidden="true" />}
                            <strong data-wrap={/\s/.test(item.title.trim()) || undefined}>
                              {item.title}
                            </strong>
                          </span>
                          <span className="calendar-event-time" aria-hidden="true">
                            <span>{start}</span>
                            {start !== end && <span>–{end}</span>}
                          </span>
                        </button>
                      </div>
                    )
                  }),
                )}
              </section>
            )
          })}
        </div>
      </div>
    </div>
  )
}

function initialEvent(day: Date): CalendarEvent {
  const now = new Date()
  const date = localDate(day)
  if (dayKey(date) === dayKey(now)) {
    date.setHours(now.getHours(), Math.floor(now.getMinutes() / 30) * 30 + 30)
    if (dayKey(date) !== dayKey(day)) date.setTime(+localDate(day, 1) - 30 * 60_000)
  } else date.setHours(9)
  return { id: '', title: '', start: +date, end: +date + 3600000 }
}

export function CalendarView({
  s,
  open,
  day,
  setDay,
}: {
  s: Snapshot
  open: (id: string) => void
  day: Date
  setDay: (date: Date) => void
}) {
  const today = localDate(new Date())
  const dayId = dayKey(day)
  const activeDay = useRef(dayId)
  const mounted = useRef(false)
  const inFlight = useRef(false)
  const dateAnchor = useRef<HTMLDivElement>(null)
  const dateButton = useRef<HTMLButtonElement>(null)
  activeDay.current = dayId
  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
    }
  }, [])

  const [showTasks, setShowTasks] = useState(false)
  const model = useTasks(s, (task) => {
    if (task.scheduledAt != null) navigate(new Date(task.scheduledAt), true)
  })
  const scheduled: CalendarItem[] = model.tasks.flatMap((task) =>
    task.topic.scheduledAt == null
      ? []
      : [
          {
            id: taskId(task),
            kind: 'task' as const,
            title: task.topic.title,
            start: task.topic.scheduledAt,
            end: taskEnd(task.topic),
            task,
          },
        ],
  )
  const [pickerDate, setPickerDate] = useState<Date>()
  const [reset, setReset] = useState(0)
  const [pendingDay, setPendingDay] = useState<string>()
  const [editor, setEditor] = useState<{ event: CalendarEvent; occurrence?: CalendarOccurrence }>()
  const view = s.prefs.calendarView === 'week' ? 'week' : 'day'
  const events = s.prefs.events ?? []
  const meetings = s.entries
    .filter((entry) => !entry.deleted && entry.kind === 'meeting')
    .map(meetingItem)
  const first = view === 'week' ? startOfWeek(day) : localDate(day)
  const last = localDate(first, view === 'week' ? 7 : 1)
  const occurrences = calendarOccurrences(events, first, last)
  const items = [
    ...meetings,
    ...scheduled,
    ...occurrences.map((event) => ({ ...event, kind: 'event' as const })),
  ].sort((a, b) => a.start - b.start || b.end - a.end)
  const daily = meetings.filter((meeting) => onDay(meeting, day))
  const summaries = s.entries.filter(
    (entry) => !entry.deleted && !entry.objectRecord && entry.kind === 'note' && entry.dayKey === dayId,
  )
  const summary = summaries.find((item) => !item.digestKey?.startsWith('weekly/'))
  const canSummarize = daily.some(
    ({ entry }) =>
      entry.notes.trim() ||
      entry.segments.some((segment) => segment.text.trim()) ||
      entry.objects.some(
        (topic) =>
          (topic.type === 'task' && s.prefs.showTasks) ||
          (topic.type === 'fact' && s.prefs.showObjects),
      ),
  )
  const provider = s.prefs.provider
  const canUseAi = s.keys[provider]
  const choosingDate = Boolean(pickerDate)

  useEffect(() => {
    if (!choosingDate) return
    function outside(event: PointerEvent) {
      if (!dateAnchor.current?.contains(event.target as Node)) setPickerDate(undefined)
    }
    function dismiss(event: globalThis.KeyboardEvent) {
      if (event.key !== 'Escape') return
      event.preventDefault()
      setPickerDate(undefined)
      dateButton.current?.focus({ preventScroll: true })
    }
    document.addEventListener('pointerdown', outside)
    document.addEventListener('keydown', dismiss)
    return () => {
      document.removeEventListener('pointerdown', outside)
      document.removeEventListener('keydown', dismiss)
    }
  }, [choosingDate])

  function navigate(date: Date, scroll = false) {
    setDay(date)
    setPickerDate(undefined)
    if (scroll) setReset((value) => value + 1)
  }

  async function summarize(ai: boolean) {
    if (inFlight.current) return
    inFlight.current = true
    setPendingDay(dayId)
    try {
      const id = await call<string>({ op: 'summary', day: dayId, ai })
      if (id && mounted.current && activeDay.current === dayId) open(id)
    } finally {
      inFlight.current = false
      if (mounted.current) setPendingDay(undefined)
    }
  }

  function editEvent(occurrence: CalendarOccurrence) {
    const event = events.find(({ id }) => id === (occurrence.series?.id ?? occurrence.id))
    if (event) setEditor({ event, occurrence: occurrence.series ? occurrence : undefined })
  }

  async function saveEvent(event: CalendarEvent, focus?: number) {
    const next = [...events.filter((existing) => existing.id !== event.id), event]
    if (!(await call<boolean>({ op: 'settings', prefs: { events: next } }))) return false
    if (focus !== undefined) navigate(localDate(new Date(focus)), true)
    return true
  }

  async function removeEvent(id: string) {
    return Boolean(
      await call<boolean>({
        op: 'settings',
        prefs: { events: events.filter((event) => event.id !== id) },
      }),
    )
  }

  function changeView(next: 'day' | 'week') {
    if (next !== view) void call({ op: 'settings', prefs: { calendarView: next } })
  }

  const openSummary = t('Открыть выжимку', 'Open summary')
  const createSummary = t('Создать выжимку', 'Create summary')
  const summaryActions = [
    ...summaries.map((item, index) => ({
      text: summaries.length === 1 ? openSummary : String(index + 1) + '. ' + item.title,
      icon: <FileText size={15} />,
      run: () => open(item.id),
    })),
    ...(canSummarize && !pendingDay
      ? [
          {
            text: summary
              ? t('Обновить выжимку локально', 'Regenerate summary locally')
              : t('Создать выжимку локально', 'Create summary locally'),
            icon: summary ? <RefreshCw size={15} /> : <FilePlus2 size={15} />,
            run: () => void summarize(false),
          },
          ...(canUseAi
            ? [
                {
                  text: summary
                    ? t(
                        `Обновить выжимку с ${providers[provider]}`,
                        `Regenerate summary with ${providers[provider]}`,
                      )
                    : t(
                        `Создать выжимку с ${providers[provider]}`,
                        `Create summary with ${providers[provider]}`,
                      ),
                  icon: <Sparkles size={15} />,
                  run: () => void summarize(true),
                },
              ]
            : []),
        ]
      : []),
  ]

  return (
    <div className="calendar-view">
      <header className="calendar-toolbar">
        <div className="calendar-period">
          <div className="calendar-navigation">
            <IconButton
              type="button"
              label={
                view === 'week'
                  ? t('Предыдущая неделя', 'Previous week')
                  : t('Предыдущий день', 'Previous day')
              }
              onClick={() => navigate(localDate(day, view === 'week' ? -7 : -1))}
            >
              <ChevronLeft size={17} aria-hidden="true" />
            </IconButton>
            <div className="calendar-date-anchor" ref={dateAnchor}>
              <button
                ref={dateButton}
                className="calendar-date-button"
                type="button"
                aria-expanded={choosingDate}
                aria-controls={choosingDate ? 'calendar-date-picker' : undefined}
                aria-label={t(
                  `Выбрать дату: ${periodTitle(day, view)}`,
                  `Choose date: ${periodTitle(day, view)}`,
                )}
                onClick={() => setPickerDate(choosingDate ? undefined : day)}
              >
                <span className="calendar-date-long">{periodTitle(day, view)}</span>
                <span className="calendar-date-short">{shortPeriod(day, view)}</span>
              </button>
              {pickerDate && (
                <div className="calendar-picker" id="calendar-date-picker">
                  <MonthPicker
                    day={pickerDate}
                    today={today}
                    items={[...meetings, ...scheduled]}
                    events={events}
                    select={setPickerDate}
                    choose={(date) => {
                      navigate(date, true)
                      dateButton.current?.focus({ preventScroll: true })
                    }}
                  />
                </div>
              )}
            </div>
            <IconButton
              type="button"
              label={
                view === 'week' ? t('Следующая неделя', 'Next week') : t('Следующий день', 'Next day')
              }
              onClick={() => navigate(localDate(day, view === 'week' ? 7 : 1))}
            >
              <ChevronRight size={17} aria-hidden="true" />
            </IconButton>
          </div>
          <button type="button" className="calendar-today" onClick={() => navigate(today, true)}>
            {t('Сегодня', 'Today')}
          </button>
        </div>
        <div className="calendar-page-actions">
          {(summaries.length > 0 || canSummarize) && (
            <div className="calendar-summary-actions">
              {summaryActions.length > 1 ? (
                <ActionMenu
                  label={summaries.length ? t('Выжимки', 'Summaries') : createSummary}
                  items={summaryActions}
                  icon={<FileText size={17} aria-hidden="true" />}
                />
              ) : (
                <IconButton
                  type="button"
                  label={
                    summaries.length
                      ? openSummary
                      : pendingDay === dayId
                        ? t('Готовим выжимку…', 'Creating summary…')
                        : createSummary
                  }
                  disabled={!summaryActions.length}
                  onClick={summaryActions[0]?.run}
                >
                  {pendingDay === dayId && !summaries.length ? (
                    <Spinner size={16} />
                  ) : (
                    <FileText size={17} />
                  )}
                </IconButton>
              )}
            </div>
          )}
          <div className="calendar-switch">
            <Segments<'day' | 'week'>
              label={t('Вид календаря', 'Calendar view')}
              value={view}
              options={[
                { id: 'day', label: t('День', 'Day') },
                { id: 'week', label: t('Неделя', 'Week') },
              ]}
              onChange={changeView}
            />
          </div>
          {s.prefs.showTasks && (
            <IconButton
              label={t('Задачи без даты', 'Unscheduled tasks')}
              aria-pressed={showTasks}
              className="calendar-task-toggle"
              onClick={() => setShowTasks(!showTasks)}
            >
              <ListTodo size={17} />
            </IconButton>
          )}
          <button
            type="button"
            className="secondary calendar-add"
            aria-label={t('Добавить событие', 'Add event')}
            data-hint={t('Добавить событие', 'Add event')}
            onClick={() => setEditor({ event: initialEvent(day) })}
          >
            <Plus size={16} aria-hidden="true" />
            <span>{t('Событие', 'Event')}</span>
          </button>
        </div>
      </header>
      <div className="calendar-layout">
        <CalendarGrid
          model={model}
          day={day}
          items={items}
          view={view}
          reset={reset}
          select={setDay}
          open={open}
          edit={editEvent}
        />
        {s.prefs.showTasks && showTasks && (
          <CalendarTasks
            model={model}
            day={day}
            start={initialEvent(day).start}
            close={() => setShowTasks(false)}
          />
        )}
      </div>
      {model.modal}
      {editor && (
        <EventEditor
          event={editor.event}
          occurrence={editor.occurrence}
          close={() => setEditor(undefined)}
          save={saveEvent}
          remove={removeEvent}
        />
      )}
    </div>
  )
}
