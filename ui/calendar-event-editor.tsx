import { Trash2 } from 'lucide-react'
import { useRef, useState, type FormEvent } from 'react'
import {
  firstCalendarStart,
  isCalendarEvent,
  maxInterval,
  maxOccurrences,
  type CalendarOccurrence,
  type EventFields,
  type Recurrence,
} from '../desktop/calendar-recurrence'
import type { CalendarEvent } from '../desktop/domain'
import { locale, t } from '../desktop/i18n'
import { IconButton, Modal } from './common'
import { DateTime, Select } from './controls'
import './event-editor.css'

type Scope = 'event' | 'series'
type Draft = {
  title: string
  start: string
  end: string
  frequency: Recurrence['frequency'] | 'none'
  interval: string
  weekdays: number[] | undefined
  monthMode: 'legacy' | 'dates' | 'weekdays'
  monthDays: number[] | undefined
  ordinal: NonNullable<Recurrence['ordinal']>
  endType: Recurrence['end']['type']
  endDate: string
  count: string
}

function localInput(time: number) {
  const date = new Date(time)
  const pad = (part: number) => String(part).padStart(2, '0')
  const day = `${String(date.getFullYear()).padStart(4, '0')}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
  return `${day}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}

function makeDraft(event: EventFields, recurrence?: Recurrence): Draft {
  return {
    title: event.title,
    start: localInput(event.start),
    end: localInput(event.end),
    frequency: recurrence?.frequency ?? 'none',
    interval: String(recurrence?.interval ?? 1),
    weekdays: recurrence?.weekdays,
    monthMode: recurrence?.monthDays
      ? 'dates'
      : recurrence?.frequency === 'monthly' && recurrence.weekdays
        ? 'weekdays'
        : recurrence?.frequency === 'monthly'
          ? 'legacy'
          : 'dates',
    monthDays: recurrence?.monthDays,
    ordinal: recurrence?.ordinal ?? 1,
    endType: recurrence?.end.type ?? 'never',
    endDate: recurrence?.end.type === 'date' ? recurrence.end.date : '',
    count: String(recurrence?.end.type === 'count' ? recurrence.end.count : 10),
  }
}

const weekDays = [1, 2, 3, 4, 5, 6, 0].map((day, index) => ({
  day,
  labelDate: new Date(2026, 0, 5 + index),
}))

function RepeatFields({
  draft,
  patch,
  disabled,
}: {
  draft: Draft
  patch: (update: Partial<Draft>) => void
  disabled: boolean
}) {
  const frequency = draft.frequency
  const startDay = draft.start.slice(0, 10)
  const monthDays = draft.monthDays ?? [new Date(draft.start).getDate()]
  const weekdays = draft.weekdays ?? [new Date(draft.start).getDay()]

  return (
    <div className="calendar-repeat">
      <div className="calendar-repeat-row calendar-repeat-frequency">
        <div className="calendar-editor-field">
          <label htmlFor="calendar-frequency">{t('Повтор', 'Repeat')}</label>
          <Select
            aria-label={t('Повтор', 'Repeat')}
            id="calendar-frequency"
            value={frequency}
            onChange={(event) => patch({ frequency: event.target.value as Draft['frequency'] })}
            disabled={disabled}
          >
            <option value="none">{t('Не повторять', 'Does not repeat')}</option>
            <option value="daily">{t('Ежедневно', 'Daily')}</option>
            <option value="weekly">{t('Еженедельно', 'Weekly')}</option>
            <option value="monthly">{t('Ежемесячно', 'Monthly')}</option>
            <option value="yearly">{t('Ежегодно', 'Yearly')}</option>
          </Select>
        </div>
        {frequency !== 'none' && (
          <label className="calendar-inline-field">
            <span>{frequency === 'monthly' ? t('Месяцев', 'Months') : t('Интервал', 'Interval')}</span>
            <input
              type="number"
              min="1"
              max={maxInterval}
              step="1"
              aria-label={
                frequency === 'monthly'
                  ? t('Повторять каждые, месяцев', 'Repeat every, months')
                  : t('Интервал повтора', 'Repeat interval')
              }
              value={draft.interval}
              onChange={(event) => patch({ interval: event.target.value })}
              required
              disabled={disabled}
            />
          </label>
        )}
      </div>
      {frequency === 'monthly' && (
        <>
          <div className="calendar-repeat-row">
            <Select
              aria-label={t('Дни месяца', 'Monthly pattern')}
              value={draft.monthMode}
              disabled={disabled}
              onChange={(event) => patch({ monthMode: event.target.value as Draft['monthMode'] })}
            >
              {draft.monthMode === 'legacy' && (
                <option value="legacy">
                  {t('В дату начала (или последний день)', 'Start date (or last day)')}
                </option>
              )}
              <option value="dates">{t('По числам месяца', 'On month dates')}</option>
              <option value="weekdays">{t('По дням недели', 'On weekdays')}</option>
            </Select>
            {draft.monthMode === 'weekdays' && (
              <Select
                aria-label={t('Порядок в месяце', 'Weekday position')}
                value={draft.ordinal}
                disabled={disabled}
                onChange={(event) => patch({ ordinal: +event.target.value as Draft['ordinal'] })}
              >
                <option value={1}>{t('Первые', 'First')}</option>
                <option value={2}>{t('Вторые', 'Second')}</option>
                <option value={3}>{t('Третьи', 'Third')}</option>
                <option value={4}>{t('Четвёртые', 'Fourth')}</option>
                <option value={-1}>{t('Последние', 'Last')}</option>
                <option value={0}>{t('Каждые', 'Every')}</option>
              </Select>
            )}
          </div>
          {draft.monthMode === 'dates' && (
            <fieldset className="calendar-repeat-days calendar-month-days" disabled={disabled}>
              <legend>{t('Числа месяца', 'Month dates')}</legend>
              <div>
                {Array.from({ length: 31 }, (_, index) => index + 1).map((day) => (
                  <button
                    type="button"
                    key={day}
                    aria-label={t(`${day}-е число`, `Day ${day}`)}
                    aria-pressed={monthDays.includes(day)}
                    onClick={() =>
                      patch({
                        monthDays: monthDays.includes(day)
                          ? monthDays.filter((value) => value !== day)
                          : [...monthDays, day],
                      })
                    }
                  >
                    {day}
                  </button>
                ))}
              </div>
              <p className="calendar-month-hint">
                {t(
                  'Если числа нет в месяце, повтор пропускается.',
                  'Dates missing from a month are skipped.',
                )}
              </p>
            </fieldset>
          )}
        </>
      )}
      {(frequency === 'weekly' || (frequency === 'monthly' && draft.monthMode === 'weekdays')) && (
        <fieldset className="calendar-repeat-days" disabled={disabled}>
          <legend>{t('Дни недели', 'Days of the week')}</legend>
          <div>
            {weekDays.map(({ day, labelDate }) => {
              const selected = weekdays.includes(day)
              return (
                <button
                  type="button"
                  aria-label={labelDate.toLocaleDateString(locale(), { weekday: 'long' })}
                  aria-pressed={selected}
                  key={day}
                  onClick={() =>
                    patch({
                      weekdays: selected
                        ? weekdays.filter((value) => value !== day)
                        : [...weekdays.filter(Number.isInteger), day],
                    })
                  }
                >
                  {labelDate.toLocaleDateString(locale(), { weekday: 'short' })}
                </button>
              )
            })}
          </div>
        </fieldset>
      )}
      {frequency !== 'none' && (
        <div className="calendar-repeat-row calendar-repeat-ending">
          <div className="calendar-editor-field">
            <label htmlFor="calendar-repeat-end">{t('Окончание повтора', 'Repeat ends')}</label>
            <Select
              aria-label={t('Окончание повтора', 'Repeat ends')}
              id="calendar-repeat-end"
              value={draft.endType}
              onChange={(event) => patch({ endType: event.target.value as Draft['endType'] })}
              disabled={disabled}
            >
              <option value="never">{t('Никогда', 'Never')}</option>
              <option value="date">{t('В дату', 'On a date')}</option>
              <option value="count">{t('После числа событий', 'After a number of events')}</option>
            </Select>
          </div>
          {draft.endType === 'count' && (
            <label className="calendar-inline-field">
              <span>{t('Событий', 'Events')}</span>
              <input
                type="number"
                min="1"
                max={maxOccurrences}
                step="1"
                value={draft.count}
                onChange={(event) => patch({ count: event.target.value })}
                required
                disabled={disabled}
              />
            </label>
          )}
          {draft.endType === 'date' && (
            <div className="calendar-editor-field">
              <label htmlFor="calendar-end-date">{t('До даты включительно', 'Through date')}</label>
              <DateTime
                id="calendar-end-date"
                aria-label={t('До даты включительно', 'Through date')}
                type="date"
                min={startDay}
                value={draft.endDate || startDay}
                onChange={(event) => patch({ endDate: event.target.value })}
                required
                disabled={disabled}
              />
            </div>
          )}
        </div>
      )}
    </div>
  )
}

function recurrenceOf(draft: Draft, first: number): Recurrence | undefined {
  if (draft.frequency === 'none') return
  const end: Recurrence['end'] =
    draft.endType === 'date'
      ? { type: 'date', date: draft.endDate || draft.start.slice(0, 10) }
      : draft.endType === 'count'
        ? { type: 'count', count: +draft.count }
        : { type: 'never' }
  return {
    frequency: draft.frequency,
    interval: +draft.interval,
    ...(draft.frequency === 'weekly' ? { weekdays: draft.weekdays ?? [new Date(first).getDay()] } : {}),
    ...(draft.frequency === 'monthly' && draft.monthMode === 'dates'
      ? { monthDays: draft.monthDays ?? [new Date(first).getDate()] }
      : {}),
    ...(draft.frequency === 'monthly' && draft.monthMode === 'weekdays'
      ? { weekdays: draft.weekdays ?? [new Date(first).getDay()], ordinal: draft.ordinal }
      : {}),
    end,
  }
}

export function EventEditor({
  event,
  occurrence,
  close,
  save,
  remove,
}: {
  event: CalendarEvent
  occurrence?: CalendarOccurrence
  close: () => void
  save: (event: CalendarEvent, focus?: number) => Promise<boolean>
  remove: (id: string) => Promise<boolean>
}) {
  const [scope, setScope] = useState<Scope>('event')
  const [drafts, setDrafts] = useState(() => ({
    event: makeDraft(occurrence ?? event),
    series: makeDraft(event, event.recurrence),
  }))
  const [pending, setPending] = useState(false)
  const inFlight = useRef(false)
  const [confirmDelete, setConfirmDelete] = useState(false)
  const [error, setError] = useState('')
  const draft = drafts[scope]
  const instance = scope === 'event' ? occurrence : undefined
  const exceptionDay = instance?.series?.day
  const baseline = instance ?? event

  function patch(update: Partial<Draft>) {
    setDrafts((value) => ({ ...value, [scope]: { ...value[scope], ...update } }))
    setError('')
  }

  function changeScope(next: Scope) {
    setScope(next)
    setError('')
  }

  async function submit(action: () => Promise<boolean>) {
    if (inFlight.current) return
    inFlight.current = true
    setPending(true)
    if (await action()) close()
    else {
      inFlight.current = false
      setPending(false)
    }
  }

  function alterOccurrence(day: string, value: EventFields | null) {
    return save({ ...event, exceptions: { ...event.exceptions, [day]: value } }, value?.start)
  }

  function saveEvent(eventSubmit: FormEvent<HTMLFormElement>) {
    eventSubmit.preventDefault()
    const first = draft.start === localInput(baseline.start) ? baseline.start : +new Date(draft.start)
    const last = draft.end === localInput(baseline.end) ? baseline.end : +new Date(draft.end)
    const title = draft.title.trim()
    if (!title) {
      setError(t('Введите название события.', 'Enter an event name.'))
      return
    }
    if (!Number.isFinite(first) || !Number.isFinite(last) || last <= first) {
      setError(t('Укажите время окончания позже начала.', 'End time must be after the start time.'))
      return
    }
    if (
      (draft.start !== localInput(baseline.start) && draft.start !== localInput(first)) ||
      (draft.end !== localInput(baseline.end) && draft.end !== localInput(last))
    ) {
      setError(
        t('Указанное время отсутствует в эту дату.', 'That local time does not exist on this date.'),
      )
      return
    }
    const fields = { title, start: first, end: last }
    if (exceptionDay) {
      void submit(() => alterOccurrence(exceptionDay, fields))
      return
    }
    const recurrence = recurrenceOf(draft, first)
    const next: CalendarEvent = { id: event.id || crypto.randomUUID(), ...fields }
    if (recurrence) {
      next.recurrence = recurrence
      if (event.exceptions) next.exceptions = event.exceptions
    }
    if (!isCalendarEvent(next)) {
      setError(
        (recurrence?.frequency === 'weekly' || recurrence?.frequency === 'monthly') &&
          recurrence.weekdays?.length === 0
          ? t('Выберите хотя бы один день недели.', 'Choose at least one weekday.')
          : recurrence?.monthDays?.length === 0
            ? t('Выберите хотя бы одно число месяца.', 'Choose at least one month date.')
            : t('Проверьте параметры повтора.', 'Check the repeat settings.'),
      )
      return
    }
    const firstOccurrence = firstCalendarStart(next)
    if (firstOccurrence === undefined) {
      setError(t('До даты окончания нет повторов.', 'No events occur by the end date.'))
      return
    }
    void submit(() => save(next, scope === 'series' && recurrence ? undefined : firstOccurrence))
  }

  const removeQuestion = exceptionDay
    ? t('Удалить только это событие?', 'Delete only this event?')
    : occurrence
      ? t(`Удалить всю серию «${event.title}»?`, `Delete the entire “${event.title}” series?`)
      : t(`Удалить событие «${event.title}»?`, `Delete “${event.title}”?`)

  return (
    <Modal
      title={event.id ? t('Изменить событие', 'Edit event') : t('Новое событие', 'New event')}
      close={() => {
        if (!pending) close()
      }}
    >
      <form className="calendar-editor" onSubmit={saveEvent}>
        <div className="calendar-editor-fields">
          {occurrence?.series && (
            <div
              className="calendar-editor-scope"
              role="group"
              aria-label={t('Изменить', 'Edit scope')}
            >
              <button
                type="button"
                aria-pressed={scope === 'event'}
                onClick={() => changeScope('event')}
                disabled={pending || confirmDelete}
              >
                {t('Только это событие', 'This event')}
              </button>
              <button
                type="button"
                aria-pressed={scope === 'series'}
                onClick={() => changeScope('series')}
                disabled={pending || confirmDelete}
              >
                {t('Вся серия', 'Entire series')}
              </button>
            </div>
          )}
          <label className="calendar-event-name">
            <span>{t('Название', 'Name')}</span>
            <input
              aria-label={t('Название', 'Name')}
              placeholder={t('Название события', 'Event name')}
              value={draft.title}
              data-initial-field
              onChange={(change) => patch({ title: change.target.value })}
              required
              disabled={pending || confirmDelete}
            />
          </label>
          <div className="calendar-editor-times">
            <div>
              <label htmlFor="calendar-event-start">{t('Начало', 'Start')}</label>
              <DateTime
                aria-label={t('Начало', 'Start')}
                id="calendar-event-start"
                value={draft.start}
                onChange={(change) => patch({ start: change.target.value })}
                required
                disabled={pending || confirmDelete}
              />
            </div>
            <div>
              <label htmlFor="calendar-event-end">{t('Окончание', 'End')}</label>
              <DateTime
                aria-label={t('Окончание', 'End')}
                id="calendar-event-end"
                value={draft.end}
                onChange={(change) => patch({ end: change.target.value })}
                required
                disabled={pending || confirmDelete}
              />
            </div>
          </div>
          {!exceptionDay && (
            <RepeatFields draft={draft} patch={patch} disabled={pending || confirmDelete} />
          )}
        </div>
        {error && (
          <p className="calendar-editor-error" role="alert">
            {error}
          </p>
        )}
        {confirmDelete ? (
          <div className="calendar-editor-confirm">
            <span>{removeQuestion}</span>
            <button
              type="button"
              className="secondary"
              onClick={() => setConfirmDelete(false)}
              disabled={pending}
            >
              {t('Отмена', 'Cancel')}
            </button>
            <button
              type="button"
              className="primary danger"
              onClick={() =>
                void submit(() =>
                  exceptionDay ? alterOccurrence(exceptionDay, null) : remove(event.id),
                )
              }
              disabled={pending}
            >
              {t('Удалить', 'Delete')}
            </button>
          </div>
        ) : (
          <div className="calendar-editor-actions">
            {event.id && (
              <IconButton
                type="button"
                className="calendar-delete"
                label={t('Удалить событие', 'Delete event')}
                onClick={() => setConfirmDelete(true)}
                disabled={pending}
              >
                <Trash2 size={16} aria-hidden="true" />
              </IconButton>
            )}
            <button type="button" className="secondary" onClick={close} disabled={pending}>
              {t('Отмена', 'Cancel')}
            </button>
            <button type="submit" className="primary" disabled={pending}>
              {t('Сохранить', 'Save')}
            </button>
          </div>
        )}
      </form>
    </Modal>
  )
}
