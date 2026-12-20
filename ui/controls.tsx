import { t, locale, uiLanguage } from '../desktop/i18n'
import {
  Children,
  Fragment,
  isValidElement,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ChangeEvent,
  type InputHTMLAttributes,
  type KeyboardEvent,
  type ReactNode,
  type SelectHTMLAttributes,
} from 'react'
import {
  Ellipsis,
  CalendarDays,
  Clock3,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
} from 'lucide-react'
import './controls.css'

type SelectProps = SelectHTMLAttributes<HTMLSelectElement> & {
  leadingIcon?: ReactNode
  optionIcon?: (value: string) => ReactNode
  optionDetail?: (value: string) => ReactNode
  onReselect?: (value: string) => void
}
type InputProps = InputHTMLAttributes<HTMLInputElement>

export function Segments<Id extends string>({
  label,
  options,
  value,
  onChange,
  disabled,
  panelId,
}: {
  label: string
  options: readonly { id: Id; label: string; icon?: ReactNode; hint?: string }[]
  value: Id
  onChange: (id: Id) => void
  disabled?: boolean
  panelId?: string
}) {
  const index = options.findIndex((item) => item.id === value)
  function navigate(event: KeyboardEvent<HTMLDivElement>) {
    const count = options.length
    const next = {
      ArrowLeft: (index + count - 1) % count,
      ArrowRight: (index + 1) % count,
      Home: 0,
      End: count - 1,
    }[event.key]
    if (next == null) return
    event.preventDefault()
    onChange(options[next].id)
    event.currentTarget.querySelectorAll('button')[next]?.focus({ preventScroll: true })
  }
  return (
    <div
      className="segments"
      role={panelId ? 'tablist' : 'group'}
      aria-label={label}
      onKeyDown={navigate}
    >
      <span
        className="segment-thumb"
        aria-hidden
        style={{ transform: `translateX(${100 * index}%)` }}
      />
      {options.map(({ id, label, icon, hint }, i) => (
        <button
          key={id}
          style={{ gridColumn: i + 1 }}
          type="button"
          disabled={disabled}
          role={panelId ? 'tab' : undefined}
          aria-pressed={panelId ? undefined : value === id}
          aria-selected={panelId ? value === id : undefined}
          aria-controls={panelId}
          aria-description={hint}
          data-hint={hint}
          tabIndex={value === id ? 0 : -1}
          onClick={() => onChange(id)}
        >
          {icon}
          {label}
        </button>
      ))}
    </div>
  )
}

function setNativeValue(element: HTMLInputElement | HTMLSelectElement, value: string) {
  Object.getOwnPropertyDescriptor(Object.getPrototypeOf(element), 'value')?.set?.call(element, value)
  element.dispatchEvent(
    new Event(element instanceof HTMLSelectElement ? 'change' : 'input', { bubbles: true }),
  )
}

export function usePanel(open: boolean, close: () => void) {
  const group = useRef<HTMLDivElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const panel = useRef<HTMLDivElement>(null)
  const closeRef = useRef(close)
  closeRef.current = close

  useLayoutEffect(() => {
    const popup = panel.current
    const anchor = group.current
    if (!open || !popup || !anchor) return

    const place = () => {
      const rect = anchor.getBoundingClientRect()
      const viewport = window.visualViewport
      const x = viewport?.offsetLeft ?? 0
      const y = viewport?.offsetTop ?? 0
      const right = x + (viewport?.width ?? window.innerWidth)
      const bottom = y + (viewport?.height ?? window.innerHeight)
      const inset = 12,
        gap = 5
      const availableWidth = Math.max(0, right - x - inset * 2)
      popup.style.maxWidth = `${availableWidth}px`
      popup.style.minWidth = `${Math.min(rect.width, availableWidth)}px`
      const width = popup.offsetWidth
      const scroller = popup.querySelector('.rs-popover-scroll')
      const naturalHeight = scroller
        ? scroller.scrollHeight + popup.clientHeight - scroller.clientHeight
        : popup.scrollHeight
      const below = bottom - Math.max(rect.bottom, y) - inset - gap
      const above = Math.min(rect.top, bottom) - y - inset - gap
      const upward = below < naturalHeight && above > below
      const maxHeight = Math.max(0, upward ? above : below)
      const height = Math.min(naturalHeight, maxHeight)
      popup.style.maxHeight = `${maxHeight}px`
      popup.style.left = `${Math.max(x + inset, Math.min(rect.left, right - inset - width))}px`
      popup.style.top = `${upward ? Math.max(y + inset, rect.top - gap - height) : Math.min(bottom - inset, rect.bottom + gap)}px`
      popup.dataset.direction = upward ? 'up' : 'down'
    }

    popup.showPopover()
    place()
    function outside(event: Event) {
      if (!event.composedPath().includes(anchor!)) closeRef.current()
    }
    function escape(event: globalThis.KeyboardEvent) {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopImmediatePropagation()
      closeRef.current()
      trigger.current?.focus({ preventScroll: true })
    }
    const observer = new ResizeObserver(place)
    observer.observe(anchor)
    observer.observe(popup)
    window.addEventListener('resize', place)
    window.addEventListener('scroll', place, true)
    window.visualViewport?.addEventListener('resize', place)
    window.visualViewport?.addEventListener('scroll', place)
    document.addEventListener('pointerdown', outside, true)
    document.addEventListener('focusin', outside, true)
    document.addEventListener('keydown', escape, true)
    return () => {
      observer.disconnect()
      window.removeEventListener('resize', place)
      window.removeEventListener('scroll', place, true)
      window.visualViewport?.removeEventListener('resize', place)
      window.visualViewport?.removeEventListener('scroll', place)
      document.removeEventListener('pointerdown', outside, true)
      document.removeEventListener('focusin', outside, true)
      document.removeEventListener('keydown', escape, true)
      if (popup.matches(':popover-open')) popup.hidePopover()
    }
  }, [open])
  return { group, trigger, panel }
}

interface Option {
  value: string
  label: string
  disabled: boolean
}

function optionsFrom(nodes: ReactNode, disabled = false): Option[] {
  return Children.toArray(nodes).flatMap((node) => {
    if (
      !isValidElement<{
        children?: ReactNode
        value?: unknown
        disabled?: boolean
        label?: string
        hidden?: boolean
      }>(node)
    )
      return []
    if (node.type === Fragment || node.type === 'optgroup')
      return optionsFrom(node.props.children, disabled || !!node.props.disabled)
    if (node.type !== 'option') return []
    const label = node.props.label ?? Children.toArray(node.props.children).join('')
    return [
      { value: String(node.props.value ?? label), label, disabled: disabled || !!node.props.disabled },
    ]
  })
}

export function Select({
  children,
  leadingIcon,
  optionIcon,
  optionDetail,
  onReselect,
  value,
  defaultValue,
  onChange,
  className = '',
  style,
  disabled,
  id,
  tabIndex,
  title,
  'aria-label': label,
  'aria-labelledby': labelledBy,
  'aria-describedby': describedBy,
  onKeyDown,
  onFocus,
  onBlur,
  onClick,
  onInvalid,
  ...nativeProps
}: SelectProps) {
  const options = optionsFrom(children)
  const [uncontrolled, setUncontrolled] = useState(() =>
    String(defaultValue ?? options.find((option) => !option.disabled)?.value ?? ''),
  )
  const selected = options.findIndex((option) => option.value === String(value ?? uncontrolled))
  const [open, setOpen] = useState(false)
  const [active, setActive] = useState(-1)
  const { group, trigger, panel } = usePanel(open, () => setOpen(false))
  const native = useRef<HTMLSelectElement>(null)
  const generated = useId()
  const listId = generated + '-list'
  const search = useRef({ text: '', time: 0 })

  useLayoutEffect(() => {
    if (open && active >= 0)
      panel.current?.children[active]?.scrollIntoView({
        block: 'nearest',
        inline: 'nearest',
        container: 'nearest',
      } as ScrollIntoViewOptions)
  }, [open, active, panel])
  useEffect(() => {
    if (disabled) setOpen(false)
  }, [disabled])

  function activate(index: number) {
    const option = options[index]
    if (!option || option.disabled) return
    if (index === selected) onReselect?.(option.value)
    else if (native.current) setNativeValue(native.current, option.value)
    setOpen(false)
    trigger.current?.focus({ preventScroll: true })
  }
  function nextFrom(index: number, direction: number) {
    for (let cursor = index + direction; cursor >= 0 && cursor < options.length; cursor += direction) {
      if (!options[cursor].disabled) return cursor
    }
    return -1
  }
  function show(direction = 1) {
    const target =
      selected >= 0 && !options[selected].disabled
        ? selected
        : nextFrom(direction > 0 ? -1 : options.length, direction)
    setActive(target)
    setOpen(true)
  }
  function keyboard(event: KeyboardEvent<HTMLButtonElement>) {
    onKeyDown?.(event as unknown as KeyboardEvent<HTMLSelectElement>)
    if (event.defaultPrevented) return
    const { key } = event
    if (key === 'Tab') {
      setOpen(false)
      return
    }
    if (['ArrowDown', 'ArrowUp', 'Home', 'End', 'Enter', ' '].includes(key)) {
      event.preventDefault()
      if (!open) {
        show(key === 'ArrowUp' || key === 'End' ? -1 : 1)
        return
      }
      if (key === 'Enter' || key === ' ') {
        activate(active)
        return
      }
      const next =
        key === 'Home'
          ? nextFrom(-1, 1)
          : key === 'End'
            ? nextFrom(options.length, -1)
            : nextFrom(active, key === 'ArrowDown' ? 1 : -1)
      if (next >= 0) setActive(next)
      return
    }
    if (key.length !== 1 || event.altKey || event.ctrlKey || event.metaKey) return
    event.preventDefault()
    const time = Date.now()
    const text = time - search.current.time < 550 ? search.current.text + key : key
    search.current = { time, text }
    const query = [...text].every((char) => char === text[0]) ? key : text
    const match = options.findIndex(
      (option) =>
        !option.disabled &&
        option.label.toLocaleLowerCase(locale()).startsWith(query.toLocaleLowerCase(locale())),
    )
    if (match >= 0) {
      setActive(match)
      if (!open) setOpen(true)
    }
  }

  return (
    <div ref={group} className={`rs-control rs-select ${className}`} style={style}>
      <button
        ref={trigger}
        id={id}
        type="button"
        className="rs-trigger"
        disabled={disabled}
        data-hint={title}
        tabIndex={tabIndex}
        role="combobox"
        aria-controls={listId}
        aria-expanded={open}
        aria-label={label}
        aria-labelledby={labelledBy}
        aria-describedby={describedBy}
        aria-activedescendant={open && active >= 0 ? `${listId}-${active}` : undefined}
        onFocus={(event) => onFocus?.(event as unknown as React.FocusEvent<HTMLSelectElement>)}
        onBlur={(event) => onBlur?.(event as unknown as React.FocusEvent<HTMLSelectElement>)}
        onKeyDown={keyboard}
        onClick={(event) => {
          onClick?.(event as unknown as React.MouseEvent<HTMLSelectElement>)
          if (!event.defaultPrevented) open ? setOpen(false) : show()
        }}
      >
        {leadingIcon}
        <span>{options[selected]?.label}</span>
        <ChevronDown size={14} aria-hidden="true" />
      </button>
      <select
        {...nativeProps}
        ref={native}
        value={value ?? uncontrolled}
        disabled={disabled}
        hidden
        onInvalid={(event) => {
          event.preventDefault()
          onInvalid?.(event)
          trigger.current?.focus()
        }}
        onChange={(event) => {
          setUncontrolled(event.target.value)
          onChange?.(event)
        }}
      >
        {children}
      </select>
      <div
        ref={panel}
        popover="manual"
        id={listId}
        role="listbox"
        aria-label={label}
        aria-labelledby={labelledBy}
        className="rs-popover rs-options"
      >
        <div className="rs-popover-scroll" role="presentation">
          {options.map((option, index) => (
            <div
              key={index}
              id={`${listId}-${index}`}
              role="option"
              aria-disabled={option.disabled || undefined}
              aria-selected={selected === index}
              data-active={active === index || undefined}
              onPointerMove={() => {
                if (!option.disabled) setActive(index)
              }}
              onMouseDown={(event) => event.preventDefault()}
              onClick={(event) => {
                // A surrounding label would forward this click to the trigger and reopen the menu.
                event.preventDefault()
                activate(index)
              }}
            >
              {open && optionIcon?.(option.value)}
              <span>
                {option.label}
                {open && optionDetail?.(option.value)}
              </span>
              {selected === index && <Check size={15} aria-hidden="true" />}
            </div>
          ))}
        </div>
      </div>
    </div>
  )
}

export function Range({ className = '', style, value, defaultValue, onChange, ...props }: InputProps) {
  const input = useRef<HTMLInputElement>(null)
  const root = useRef<HTMLSpanElement>(null)
  function paint() {
    const element = input.current
    if (!element || !root.current) return
    const min = +(element.min || 0),
      max = +(element.max || 100)
    const pct = max > min ? (element.valueAsNumber - min) / (max - min) : 0
    root.current.style.setProperty('--rs-progress', `${Math.min(1, Math.max(0, pct)) * 100}%`)
  }
  useLayoutEffect(paint)
  return (
    <span
      ref={root}
      className={`rs-range ${className}`}
      style={style}
      data-disabled={props.disabled || undefined}
    >
      <span className="rs-range-rail" aria-hidden="true" />
      <input
        {...props}
        type="range"
        ref={input}
        value={value}
        defaultValue={defaultValue}
        onChange={(event) => {
          paint()
          onChange?.(event)
        }}
      />
    </span>
  )
}

const pad = (value: number) => String(value).padStart(2, '0')
const dateMonth = (date: Date) => date.toLocaleDateString(locale(), { year: 'numeric', month: 'long' })
const dateLabel = (date: Date) => date.toLocaleDateString(locale(), { dateStyle: 'full' })

function localDate(year: number, month: number, day: number) {
  const date = new Date(0)
  date.setFullYear(year, month, day)
  date.setHours(0, 0, 0, 0)
  return date
}

const keyOf = (date: Date) =>
  `${String(date.getFullYear()).padStart(4, '0')}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
const clockOf = (date: Date) => `${pad(date.getHours())}:${pad(date.getMinutes())}`

function parseDateTime(raw: string, dateOnly = false) {
  const value = raw.trim() + (dateOnly ? ' 00:00' : '')
  const local = /^(\d{2})\.(\d{2})\.(\d{4})[ ,]+(\d{2}):(\d{2})$/.exec(value)
  const english = /^(\d{1,2})\/(\d{1,2})\/(\d{4})[ ,]+(\d{2}):(\d{2})$/.exec(value)
  const iso = /^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})$/.exec(value)
  const match = local ?? english ?? iso
  if (!match) return ''
  const [, a, b, c, h, m] = match
  const [year, month, day] = local ? [+c, +b, +a] : english ? [+c, +a, +b] : [+a, +b, +c]
  const date = localDate(year, month - 1, day)
  if (
    date.getFullYear() !== year ||
    date.getMonth() + 1 !== month ||
    date.getDate() !== day ||
    +h > 23 ||
    +m > 59 ||
    year < 1
  )
    return ''
  return dateOnly ? keyOf(date) : `${keyOf(date)}T${h}:${m}`
}

function displayDateTime(iso: string, dateOnly: boolean) {
  const [date, time] = iso.split('T')
  if (!date) return ''
  const [year, month, day] = date.split('-')
  const label = uiLanguage() === 'en' ? `${month}/${day}/${year}` : `${day}.${month}.${year}`
  return dateOnly ? label : `${label} ${time.slice(0, 5)}`
}

function DatePanel({
  value,
  choose,
  panelId,
  panelRef,
  dateOnly,
  minDay,
}: {
  dateOnly: boolean
  minDay?: string
  value: string
  choose: (next: string) => void
  panelId: string
  panelRef: React.RefObject<HTMLDivElement | null>
}) {
  const now = new Date()
  const [initialDate, selectedTime] = value.split('T')
  const candidate = initialDate || keyOf(now)
  const [selectedDate, setSelectedDate] = useState(minDay && candidate < minDay ? minDay : candidate)
  const [year, month] = selectedDate.split('-').map(Number)
  const [initialMonth, setMonth] = useState(() =>
    localDate(year || now.getFullYear(), month ? month - 1 : now.getMonth(), 1),
  )
  const [hourMinute, setTime] = useState(selectedTime?.slice(0, 5) ?? clockOf(now))
  const gridStart = localDate(
    initialMonth.getFullYear(),
    initialMonth.getMonth(),
    1 - ((initialMonth.getDay() + 6) % 7),
  )
  const focusDate =
    year && month === initialMonth.getMonth() + 1 && year === initialMonth.getFullYear()
      ? selectedDate
      : keyOf(localDate(initialMonth.getFullYear(), initialMonth.getMonth(), 1))
  const [focusedDate, setFocusedDate] = useState(focusDate)
  const currentMonth = keyOf(initialMonth).slice(0, 7)
  const preferredDate = focusedDate.slice(0, 7) === currentMonth ? focusedDate : focusDate
  const tabDate = minDay && preferredDate < minDay ? minDay : preferredDate
  const pendingFocus = useRef<string | null>(null)
  useLayoutEffect(() => {
    if (!pendingFocus.current) return
    panelRef.current?.querySelector<HTMLButtonElement>(`[data-date="${pendingFocus.current}"]`)?.focus()
    pendingFocus.current = null
  }, [initialMonth, focusedDate, panelRef])
  const timeValid = /^(?:[01]\d|2[0-3]):[0-5]\d$/.test(hourMinute)

  return (
    <div className="rs-date-content">
      <div className="rs-date-heading">
        <strong id={panelId + '-heading'}>{dateMonth(initialMonth)}</strong>
        <button
          type="button"
          aria-label={t('Предыдущий месяц', 'Previous month')}
          disabled={!!minDay && minDay.slice(0, 7) >= currentMonth}
          onClick={() =>
            setMonth(localDate(initialMonth.getFullYear(), initialMonth.getMonth() - 1, 1))
          }
        >
          <ChevronLeft size={16} />
        </button>
        <button
          type="button"
          aria-label={t('Следующий месяц', 'Next month')}
          onClick={() =>
            setMonth(localDate(initialMonth.getFullYear(), initialMonth.getMonth() + 1, 1))
          }
        >
          <ChevronRight size={16} />
        </button>
      </div>
      <div className="rs-date-grid">
        {Array.from({ length: 7 }, (_, index) =>
          localDate(gridStart.getFullYear(), gridStart.getMonth(), gridStart.getDate() + index)
            .toLocaleDateString(locale(), { weekday: 'short' })
            .replace(/^./, (letter) => letter.toLocaleUpperCase(locale())),
        ).map((day) => (
          <span key={day} aria-hidden="true">
            {day}
          </span>
        ))}
        {Array.from({ length: 42 }, (_, index) => {
          const date = localDate(
            gridStart.getFullYear(),
            gridStart.getMonth(),
            gridStart.getDate() + index,
          )
          const key = keyOf(date)
          return (
            <button
              type="button"
              key={key}
              aria-label={dateLabel(date)}
              aria-pressed={key === selectedDate}
              aria-current={key === keyOf(now) ? 'date' : undefined}
              data-outside={date.getMonth() !== initialMonth.getMonth() || undefined}
              tabIndex={key === tabDate ? 0 : -1}
              onFocus={() => setFocusedDate(key)}
              onKeyDown={(event) => {
                const offsets: Record<string, number> = {
                  ArrowLeft: -1,
                  ArrowRight: 1,
                  ArrowUp: -7,
                  ArrowDown: 7,
                }
                let next: Date
                if (event.key === 'PageUp' || event.key === 'PageDown') {
                  const direction = event.key === 'PageUp' ? -1 : 1
                  const targetMonth = localDate(date.getFullYear(), date.getMonth() + direction, 1)
                  const lastDay = localDate(
                    targetMonth.getFullYear(),
                    targetMonth.getMonth() + 1,
                    0,
                  ).getDate()
                  next = localDate(
                    targetMonth.getFullYear(),
                    targetMonth.getMonth(),
                    Math.min(date.getDate(), lastDay),
                  )
                } else {
                  const offset =
                    event.key === 'Home'
                      ? -((date.getDay() + 6) % 7)
                      : event.key === 'End'
                        ? 6 - ((date.getDay() + 6) % 7)
                        : offsets[event.key]
                  if (offset === undefined) return
                  next = localDate(date.getFullYear(), date.getMonth(), date.getDate() + offset)
                }
                event.preventDefault()
                const nextKey = keyOf(next)
                if (minDay && nextKey < minDay) return
                pendingFocus.current = nextKey
                setFocusedDate(nextKey)
                setMonth(localDate(next.getFullYear(), next.getMonth(), 1))
              }}
              disabled={!!minDay && key < minDay}
              data-date={key}
              onClick={() => (dateOnly ? choose(key) : setSelectedDate(key))}
            >
              {date.getDate()}
            </button>
          )
        })}
      </div>
      {!dateOnly && (
        <div className="rs-date-footer">
          <label className="rs-time-field">
            <span>{t('Время', 'Time')}</span>
            <span className="rs-time-input">
              <Clock3 size={15} aria-hidden="true" />
              <input
                type="text"
                inputMode="numeric"
                autoComplete="off"
                spellCheck={false}
                maxLength={5}
                aria-label={t('Время', 'Time')}
                placeholder={t('ЧЧ:ММ', 'HH:MM')}
                aria-invalid={!timeValid || undefined}
                value={hourMinute}
                onChange={(event) => setTime(event.target.value)}
                onFocus={(event) => event.currentTarget.select()}
                onKeyDown={(event) => {
                  if ((event.key === 'ArrowUp' || event.key === 'ArrowDown') && timeValid) {
                    event.preventDefault()
                    const [hours, minutes] = hourMinute.split(':').map(Number)
                    const delta = event.currentTarget.selectionStart === 0 || event.shiftKey ? 60 : 1
                    const total =
                      (hours * 60 + minutes + (event.key === 'ArrowUp' ? delta : -delta) + 1440) % 1440
                    setTime(`${pad(Math.floor(total / 60))}:${pad(total % 60)}`)
                  }
                  if (event.key === 'Enter' && timeValid) {
                    event.preventDefault()
                    choose(`${selectedDate}T${hourMinute}`)
                  }
                }}
              />
            </span>
          </label>
          <button
            type="button"
            className="secondary"
            disabled={!timeValid}
            onClick={() => choose(`${selectedDate}T${hourMinute}`)}
          >
            {t('Готово', 'Done')}
          </button>
        </div>
      )}
    </div>
  )
}

/** A date label opens the app calendar directly, without an intermediate input dialog. */
export function DatePopover({
  value,
  onChange,
  children,
  className = '',
  disabled,
  label,
}: {
  value: string
  onChange: (value: string) => void
  children: ReactNode
  className?: string
  disabled?: boolean
  label: string
}) {
  const [open, setOpen] = useState(false)
  const { group, trigger, panel } = usePanel(open, () => setOpen(false))
  const panelId = useId()
  useEffect(() => {
    if (!open) return
    panel.current
      ?.querySelector<HTMLButtonElement>('[data-date][tabindex="0"]')
      ?.focus({ preventScroll: true })
  }, [open])
  return (
    <div ref={group} className="rs-control rs-date-label">
      <button
        ref={trigger}
        type="button"
        className={className}
        disabled={disabled}
        aria-label={label}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={panelId}
        onClick={() => setOpen(!open)}
      >
        {children}
      </button>
      <div
        ref={panel}
        id={panelId}
        className="rs-popover rs-date-popover"
        popover="manual"
        role="dialog"
        aria-label={t('Дата и время', 'Date and time')}
      >
        <div className="rs-popover-scroll">
          {open && (
            <DatePanel
              value={value}
              dateOnly={false}
              panelId={panelId}
              panelRef={panel}
              choose={(next) => {
                onChange(next)
                setOpen(false)
                trigger.current?.focus({ preventScroll: true })
              }}
            />
          )}
        </div>
      </div>
    </div>
  )
}

export function DateTime({
  value,
  defaultValue,
  onChange,
  className = '',
  style,
  disabled,
  readOnly,
  id,
  name,
  form,
  min,
  max,
  step,
  required,
  type,
  placeholder,
  ...textProps
}: InputProps) {
  const dateOnly = type === 'date'
  const parse = (raw: string) => parseDateTime(raw, dateOnly)
  const [uncontrolled, setUncontrolled] = useState(() => String(defaultValue ?? ''))
  const iso = String(value ?? uncontrolled)
  const [draft, setDraft] = useState<string>()
  const [open, setOpen] = useState(false)
  const { group, trigger, panel } = usePanel(open, () => setOpen(false))
  const text = useRef<HTMLInputElement>(null)
  const native = useRef<HTMLInputElement>(null)
  const panelId = useId()

  useEffect(() => {
    if (disabled || readOnly) setOpen(false)
  }, [disabled, readOnly])

  const display = draft ?? displayDateTime(iso, dateOnly)
  const invalid = Boolean(draft && !parse(draft))
  const dateError = dateOnly
    ? t('Введите дату в формате ДД.ММ.ГГГГ', 'Enter date as MM/DD/YYYY')
    : t('Введите дату и время в формате ДД.ММ.ГГГГ ЧЧ:ММ', 'Enter date and time as MM/DD/YYYY HH:MM')
  useLayoutEffect(() => {
    text.current?.setCustomValidity(invalid ? dateError : '')
  }, [invalid, dateError])
  function commit(next: string) {
    if (native.current && next !== native.current.value) setNativeValue(native.current, next)
  }
  function nativeChange(event: ChangeEvent<HTMLInputElement>) {
    setUncontrolled(event.target.value)
    onChange?.(event)
  }
  function choose(next: string) {
    setDraft(undefined)
    text.current?.setCustomValidity('')
    commit(next)
    setOpen(false)
    trigger.current?.focus({ preventScroll: true })
  }

  return (
    <div className={`rs-control rs-datetime ${className}`} style={style} ref={group}>
      <input
        {...textProps}
        type="text"
        className="rs-datetime-text"
        ref={text}
        id={id}
        disabled={disabled}
        readOnly={readOnly}
        required={required}
        placeholder={
          placeholder ??
          (dateOnly ? t('ДД.ММ.ГГГГ', 'MM/DD/YYYY') : t('ДД.ММ.ГГГГ ЧЧ:ММ', 'MM/DD/YYYY HH:MM'))
        }
        value={display}
        aria-invalid={invalid || textProps['aria-invalid']}
        onInvalid={(event) => {
          event.preventDefault()
          textProps.onInvalid?.(event)
          event.currentTarget.focus()
        }}
        onChange={(event) => {
          const next = event.target.value
          const parsed = parse(next)
          setDraft(next)
          event.target.setCustomValidity(!next || parsed ? '' : dateError)
          commit(parsed)
        }}
        onKeyDown={(event) => {
          textProps.onKeyDown?.(event)
          if (!event.defaultPrevented && event.key === 'ArrowDown' && !disabled && !readOnly) {
            event.preventDefault()
            setOpen(true)
            requestAnimationFrame(() =>
              panel.current?.querySelector<HTMLButtonElement>('[data-date][tabindex="0"]')?.focus(),
            )
          }
        }}
        onBlur={(event) => {
          if (!display || parse(display)) setDraft(undefined)
          textProps.onBlur?.(event)
        }}
      />
      <input
        type={dateOnly ? 'date' : 'datetime-local'}
        value={iso}
        ref={native}
        hidden
        name={name}
        form={form}
        onChange={nativeChange}
        disabled={disabled}
        readOnly={readOnly}
        min={min}
        max={max}
        step={step}
        required={required}
        onInvalid={(event) => {
          event.preventDefault()
          textProps.onInvalid?.(event)
          text.current?.focus()
        }}
      />
      <button
        type="button"
        className="rs-date-trigger"
        ref={trigger}
        disabled={disabled || readOnly}
        onClick={() => setOpen(!open)}
        aria-label={
          dateOnly
            ? t('Выбрать дату', 'Choose date')
            : t('Выбрать дату и время', 'Choose date and time')
        }
        aria-haspopup="dialog"
        aria-controls={panelId}
        aria-expanded={open}
      >
        <CalendarDays size={16} aria-hidden="true" />
      </button>
      <div
        className="rs-popover rs-date-popover"
        id={panelId}
        ref={panel}
        popover="manual"
        role="dialog"
        aria-label={dateOnly ? t('Дата', 'Date') : t('Дата и время', 'Date and time')}
      >
        <div className="rs-popover-scroll">
          {open && (
            <DatePanel
              value={iso}
              choose={choose}
              panelId={panelId}
              panelRef={panel}
              dateOnly={dateOnly}
              minDay={dateOnly && typeof min === 'string' ? min : undefined}
            />
          )}
        </div>
      </div>
    </div>
  )
}

export function ActionMenu({
  label,
  items,
  icon,
}: {
  label: string
  items: { text: string; icon: ReactNode; detail?: ReactNode; run: () => void }[]
  icon?: ReactNode
}) {
  const [open, setOpen] = useState(false)
  const { group, trigger, panel } = usePanel(open, () => setOpen(false))
  return (
    <div ref={group} className="rs-control">
      <button
        className="icon"
        aria-label={label}
        data-hint={label}
        ref={trigger}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {icon ?? <Ellipsis size={18} />}
      </button>
      <div
        className="rs-popover rs-actions"
        ref={panel}
        popover="manual"
        role="menu"
        aria-label={label}
      >
        <div className="rs-popover-scroll" role="presentation">
          {open &&
            items.map(({ text, icon, detail, run }) => (
              <button
                key={text}
                role="menuitem"
                onClick={() => {
                  setOpen(false)
                  run()
                }}
              >
                {icon}
                {detail ? (
                  <span>
                    {text}
                    {detail}
                  </span>
                ) : (
                  text
                )}
              </button>
            ))}
        </div>
      </div>
    </div>
  )
}
