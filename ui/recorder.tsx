import { Spinner } from './spinner'
import { t, locale } from '../desktop/i18n'
import { useState, useEffect, useLayoutEffect, useRef, useId, type ReactNode } from 'react'
import {
  Mic,
  Video,
  Square,
  Pause,
  Play,
  Expand,
  GripVertical,
  Check,
  Monitor,
  AudioWaveform,
  Pin,
  PinOff,
} from 'lucide-react'
import type { AudioInput, Snapshot, CaptureState, SourceApp, Entry } from '../desktop/domain'
import { IconButton, time, act, call, compact, icons, singular } from './common'
import { Segments, Select } from './controls'
import { shortcutLabel } from './shortcut'
import './sources.css'
export function RecorderBar({ s, access }: { s: Snapshot; access: () => void }) {
  const [state, set] = useState<CaptureState | null>(s.active)
  const titleFlush = useRef<() => Promise<void>>(async () => {})
  async function stop() {
    await titleFlush.current()
    await call({ op: 'stop' })
  }
  const activeEntry = s.entries.find((entry) => entry.id === state?.entryId)
  const choice = s.recordMode
  const { mic, pid, name, apps } = s.input
  useEffect(() => set(s.active), [s.active])
  useEffect(() => window.resona.onLevel(set), [])
  function start() {
    if (
      s.mac &&
      (((choice === 'note' || mic) && s.permissions.mic !== 'granted' && !s.verified.mic) ||
        (choice === 'meeting' && s.permissions.system !== 'granted' && !s.verified.system))
    ) {
      access()
      return
    }
    void call({
      op: 'start',
      kind: choice,
      mic: choice === 'note' || mic,
      pid: choice === 'meeting' ? pid : 0,
      source: choice === 'meeting' ? name : 'Микрофон',
      apps: choice === 'meeting' ? apps : undefined,
    })
  }
  const workId = s.queue[0] ?? s.analyzing[0]
  const processing = compact && !state && !!workId
  const box = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = box.current
    if (!el || !compact) return
    let previous = el.offsetWidth
    const frame = el.querySelector('.surface')!
    const resize = new ResizeObserver(([{ borderBoxSize }]) => {
      const width = borderBoxSize[0].inlineSize
      if (
        width &&
        previous &&
        Math.abs(width - previous) > 1 &&
        !matchMedia('(prefers-reduced-motion: reduce)').matches
      ) {
        frame.getAnimations().forEach((a) => a.cancel())
        frame.animate([{ transform: 'scaleX(' + previous / width + ')' }, { transform: 'scaleX(1)' }], {
          duration: 245,
          easing: 'cubic-bezier(.2,.8,.25,1)',
        })
      }
      previous = width
    })
    resize.observe(el)
    return () => resize.disconnect()
  }, [!!state?.quiet])
  const Type = icons[state?.kind ?? choice]
  const percent = s.progress[s.queue[0]]
  const expand = compact && (
    <IconButton label={t('Развернуть приложение', 'Expand app')} onClick={act({ op: 'library' })}>
      <Expand size={16} />
    </IconButton>
  )
  const stopLabel = t('Остановить и сохранить', 'Stop and save')
  const stopHint = recordingHint(
    stopLabel,
    state?.kind === 'meeting' ? s.prefs.meetingKeys.stop : '',
    s.mac,
  )
  if (state?.quiet)
    return (
      <div
        ref={box}
        className={'recorder silence-alert appear ' + (compact ? 'floating' : 'dock')}
        role="alert"
      >
        <span className="surface" aria-hidden="true" />
        {expand}
        <div>
          <strong>{t('Продолжать запись?', 'Continue recording?')}</strong>
          <small>
            {t(`Нет звука ${state.quiet} мин`, `No audio for ${state.quiet} min`)} ·{' '}
            {time(state.elapsed)}
          </small>
        </div>
        <button className="secondary" data-hint={stopHint} onClick={() => void stop()}>
          {compact ? t('Стоп', 'Stop') : t('Завершить', 'Stop')}
        </button>
        <button className="primary" onClick={act({ op: 'keep' })}>
          {t('Да', 'Continue')}
        </button>
      </div>
    )
  const record = (
    <button
      className="record"
      aria-label={
        choice === 'meeting'
          ? t('Записать встречу', 'Record meeting')
          : t('Записать заметку', 'Record note')
      }
      data-hint={recordingHint(
        t('Начать запись', 'Start recording'),
        choice === 'meeting' ? s.prefs.meetingKeys.start : '',
        s.mac,
      )}
      onClick={start}
    >
      <span />
      {!compact && t('Записать', 'Record')}
    </button>
  )
  const progressLabel = s.queue.length
    ? t('Расшифровка', 'Transcribing') + (percent != null ? ' ' + percent + '%' : '')
    : t('Анализ', 'Analyzing')
  const showIcons = compact && processing
  return (
    <>
      <div
        ref={box}
        className={
          'recorder ' +
          (compact ? 'floating' : 'dock') +
          (processing ? ' thinking' : '') +
          (state ? ' live' : '')
        }
      >
        <span className="surface" aria-hidden="true" />
        {processing && (
          <span
            className="processing"
            role="status"
            aria-label={progressLabel}
            data-hint={compact ? progressLabel : undefined}
          >
            {compact && <Spinner size={14} />}
            {compact && s.queue.length
              ? percent == null
                ? t('Текст', 'Text')
                : percent + '%'
              : progressLabel}
          </span>
        )}
        {state ? (
          <>
            <div className="current appear">
              {!compact && state.kind !== 'meeting' && <Type />}
              <div>
                {!compact && state.kind === 'meeting' && activeEntry ? (
                  <RecordingTitle key={activeEntry.id} entry={activeEntry} flushRef={titleFlush} />
                ) : (
                  <strong>
                    {state.starting
                      ? t('Подключение', 'Connecting')
                      : state.paused
                        ? t('На паузе', 'Paused')
                        : state.handsFree
                          ? t('Без рук', 'Hands-free')
                          : singular[state.kind]}
                  </strong>
                )}
                <div className="time">{time(state.elapsed)}</div>
              </div>
            </div>
            <span className="meters">
              {state.kind === 'meeting' && <RecordingWave system sample={state} level={state.system} />}
              {(state.kind !== 'meeting' || mic) && (
                <RecordingWave sample={state} level={state.mic} />
              )}{' '}
            </span>
            <IconButton
              label={state.paused ? t('Продолжить', 'Resume') : t('Пауза', 'Pause')}
              disabled={state.starting}
              onClick={act({ op: 'pause' })}
            >
              {state.paused ? <Play fill="currentColor" /> : <Pause fill="currentColor" />}
            </IconButton>
            <IconButton className="stop" label={stopLabel} title={stopHint} onClick={() => void stop()}>
              <Square fill="currentColor" size={15} />
            </IconButton>
          </>
        ) : (
          <>
            {compact && record}
            <Segments<Snapshot['recordMode']>
              label={t('Режим записи', 'Recording mode')}
              value={choice}
              options={[
                {
                  id: 'meeting',
                  label: singular.meeting,
                  icon: showIcons && <Video />,
                  hint: compact && processing ? singular.meeting : undefined,
                },
                {
                  id: 'note',
                  label: singular.note,
                  icon: showIcons && <Mic />,
                  hint: compact && processing ? singular.note : undefined,
                },
              ]}
              onChange={(value) => void call({ op: 'recordMode', value })}
            />
            {!compact && record}
            {choice === 'meeting' ? (
              <AudioSources input={s.input} micId={s.prefs.micId} />
            ) : (
              <NoteMicrophone micId={s.prefs.micId} />
            )}
          </>
        )}
        {compact && (
          <div
            className="window-tools"
            role="group"
            aria-label={t('Управление окном', 'Window controls')}
          >
            <IconButton
              label={
                s.prefs.pinned
                  ? t('Открепить окно', 'Unpin window')
                  : t('Поверх других окон', 'Keep on top')
              }
              aria-pressed={s.prefs.pinned}
              onClick={act({ op: 'settings', prefs: { pinned: !s.prefs.pinned } })}
            >
              {s.prefs.pinned ? <Pin size={15} fill="currentColor" /> : <PinOff size={15} />}
            </IconButton>
            {expand}
            <GripVertical className="grip" aria-hidden size={16} />
          </div>
        )}
      </div>
    </>
  )
}

function RecordingTitle({
  entry,
  flushRef,
}: {
  entry: Entry
  flushRef: { current: () => Promise<void> }
}) {
  const [title, setTitle] = useState(entry.titleSource === 'default' ? '' : entry.title)
  const pending = useRef<string | undefined>(undefined)
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const flight = useRef<Promise<void>>(Promise.resolve())
  function flush() {
    clearTimeout(timer.current)
    const value = pending.current
    pending.current = undefined
    if (value !== undefined) {
      flight.current = flight.current.then(async () => {
        await call({ op: 'recordingTitle', id: entry.id, title: value })
      })
    }
    return flight.current
  }
  flushRef.current = flush
  useEffect(
    () => () => {
      void flush()
    },
    [],
  )
  return (
    <input
      autoFocus
      className="recording-title"
      aria-label={t('Название встречи', 'Meeting title')}
      placeholder={
        entry.titleSource === 'default' ? entry.title : t('Название встречи', 'Meeting title')
      }
      value={title}
      maxLength={240}
      onChange={(event) => {
        setTitle(event.target.value)
        pending.current = event.target.value
        clearTimeout(timer.current)
        timer.current = setTimeout(() => void flush(), 450)
      }}
      onBlur={() => void flush()}
      onKeyDown={(event) => {
        if (event.key === 'Enter') {
          event.preventDefault()
          event.currentTarget.blur()
        }
      }}
    />
  )
}

// Capture packets drive the history. No timer or decorative animation runs between packets.
function RecordingWave({
  sample,
  level,
  system = false,
}: {
  sample: CaptureState
  level: number
  system?: boolean
}) {
  const [history, setHistory] = useState(() => Array<number>(22).fill(0))
  useEffect(() => {
    if (document.hidden || sample.paused || sample.starting) return
    const normalized = Math.min(1, Math.max(0, Number.isFinite(level) ? level : 0))
    const amplitude = normalized <= 0.003 ? 0 : Math.min(1, Math.sqrt(normalized) * 1.65)
    setHistory((previous) => [...previous.slice(1), amplitude])
  }, [sample, level])
  return (
    <span aria-hidden className="wave recording-wave" data-channel={system ? 'system' : 'mic'}>
      {history.map((amplitude, index) => (
        <i key={index} style={{ transform: `scaleY(${0.09 + amplitude * 0.91})` }} />
      ))}
    </span>
  )
}

function recordingHint(label: string, key: string, mac: boolean) {
  return key ? label + ' · ' + shortcutLabel(key.replace(/\bCommand\b/g, 'Meta'), mac) : label
}

function SourcePopover({
  label,
  hint = label,
  icon,
  children,
}: {
  label: string
  hint?: string
  icon: ReactNode
  children: (close: () => void, titleId: string) => ReactNode
}) {
  const titleId = useId()
  const trigger = useRef<HTMLButtonElement>(null)
  const panel = useRef<HTMLDivElement>(null)
  const expanding = useRef(false)
  const [open, setOpen] = useState(false)
  function close() {
    setOpen(false)
    trigger.current?.focus({ preventScroll: true })
  }

  useLayoutEffect(() => {
    if (!open) return
    const popup = panel.current!
    const dock = trigger.current!.closest('.recorder')!
    const place = () => {
      const anchor = trigger.current!.getBoundingClientRect()
      const bounds = dock.getBoundingClientRect()
      const below = compact && document.documentElement.classList.contains('open-below')
      popup.style.left = Math.max(9, Math.min(anchor.left, innerWidth - popup.offsetWidth - 9)) + 'px'
      popup.style.top = below ? bounds.bottom + 5 + 'px' : 'auto'
      popup.style.bottom = below ? 'auto' : innerHeight - bounds.top + 5 + 'px'
      popup.style.maxHeight =
        Math.max(0, (below ? innerHeight - bounds.bottom : bounds.top) - 14) + 'px'
    }
    const hide = () => {
      if (document.hidden) setOpen(false)
    }
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopImmediatePropagation()
      close()
    }
    popup.showPopover()
    place()
    popup.focus({ preventScroll: true })
    const resize = new ResizeObserver(place)
    resize.observe(dock)
    window.addEventListener('resize', place)
    document.addEventListener('visibilitychange', hide)
    document.addEventListener('keydown', escape, true)
    return () => {
      resize.disconnect()
      window.removeEventListener('resize', place)
      document.removeEventListener('visibilitychange', hide)
      document.removeEventListener('keydown', escape, true)
      if (popup.matches(':popover-open')) popup.hidePopover()
      if (compact) {
        document.documentElement.classList.remove('open-below')
        void call({ op: 'expand', active: false })
      }
    }
  }, [open])

  async function toggle() {
    if (open) {
      close()
      return
    }
    if (compact) {
      if (expanding.current) return
      expanding.current = true
      const side = await call<string>({ op: 'expand', active: true })
      expanding.current = false
      if (!side) return
      if (!trigger.current || document.hidden) {
        void call({ op: 'expand', active: false })
        return
      }
      document.documentElement.classList.toggle('open-below', side === 'below')
    }
    setOpen(true)
  }

  return (
    <>
      <button
        ref={trigger}
        type="button"
        className="icon source-trigger"
        aria-label={label}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={titleId + '-panel'}
        data-hint={open ? undefined : hint}
        onClick={toggle}
      >
        {icon}
      </button>
      <div
        ref={panel}
        id={titleId + '-panel'}
        className="audio-sources"
        popover="auto"
        role="dialog"
        aria-labelledby={titleId}
        tabIndex={-1}
        onToggle={(event) => {
          if (event.target === event.currentTarget && event.newState === 'closed') setOpen(false)
        }}
      >
        {open && children(close, titleId)}
      </div>
    </>
  )
}

function AudioSources({ input, micId }: { input: AudioInput; micId: string }) {
  const current = input.apps ?? (input.pid ? [{ pid: input.pid, name: input.name }] : [])
  const summary = current.length
    ? new Intl.ListFormat(locale()).format(current.map((app) => app.name))
    : t('Весь компьютер', 'Entire computer')
  const label = t('Настроить звук встречи', 'Configure meeting audio')
  return (
    <SourcePopover
      label={label}
      hint={label + ' · ' + summary + (input.mic ? t(' + микрофон', ' + mic') : '')}
      icon={<AudioWaveform size={17} />}
    >
      {(close, titleId) => (
        <MeetingSources input={input} micId={micId} current={current} close={close} titleId={titleId} />
      )}
    </SourcePopover>
  )
}

function MeetingSources({
  input,
  micId,
  current,
  close,
  titleId,
}: {
  input: AudioInput
  micId: string
  current: SourceApp[]
  close: () => void
  titleId: string
}) {
  const [available, setAvailable] = useState<SourceApp[] | null>()
  const [selected, setSelected] = useState(current)
  const [microphone, setMicrophone] = useState(input.mic ? micId : '__none__')
  const [devices, setDevices] = useState<{ id: string; name: string }[]>([])
  const [saving, setSaving] = useState(false)
  useEffect(() => {
    let active = true
    void call<typeof devices>({ op: 'microphones' }).then((list) => {
      if (active && list) setDevices(list)
    })
    return () => {
      active = false
    }
  }, [])
  const entire = t('Весь компьютер', 'Entire computer')
  const micLabel = t('Микрофон', 'Microphone')

  useEffect(() => {
    let active = true
    void call<SourceApp[]>({ op: 'apps' }).then((list) => {
      if (active) setAvailable(list?.sort((a, b) => a.name.localeCompare(b.name, locale())) ?? null)
    })
    return () => {
      active = false
    }
  }, [])

  const sameApp = (a: SourceApp, b: SourceApp) => a.pid === b.pid && a.name === b.name
  const apps = [
    ...(available ?? []),
    ...selected.filter((app) => !available?.some((candidate) => sameApp(app, candidate))),
  ]
  async function apply() {
    setSaving(true)
    const saved = await call<boolean>({
      op: 'input',
      micId: microphone === '__none__' ? undefined : microphone,
      input: {
        pid: selected[0]?.pid ?? 0,
        name: selected[0]?.name ?? 'Весь компьютер',
        apps: selected,
        mic: microphone !== '__none__',
      },
    })
    setSaving(false)
    if (saved) close()
  }

  return (
    <>
      <h2 id={titleId}>{t('Источники звука', 'Audio sources')}</h2>
      <div className="audio-sources-system">
        <button
          type="button"
          className="audio-source-option"
          aria-pressed={selected.length === 0}
          onClick={() => setSelected([])}
        >
          <Monitor size={16} />
          <span>{entire}</span>
          {selected.length === 0 && <Check size={15} />}
        </button>
        <div className="audio-sources-heading" id={titleId + '-apps'}>
          {t('Приложения', 'Apps')}
        </div>
        <div className="audio-sources-apps" role="group" aria-labelledby={titleId + '-apps'}>
          {apps.map((app) => {
            const checked = selected.some((item) => sameApp(item, app))
            const missing = available && !available.some((item) => sameApp(item, app))
            const duplicate = apps.some((item) => item.name === app.name && !sameApp(item, app))
            return (
              <button
                key={app.pid + ':' + app.name}
                type="button"
                className="audio-source-option"
                role="checkbox"
                aria-checked={checked}
                onClick={() =>
                  setSelected((items) =>
                    checked ? items.filter((item) => !sameApp(item, app)) : [...items, app],
                  )
                }
              >
                <i className="audio-source-checkbox" aria-hidden="true">
                  {checked && <Check size={12} />}
                </i>
                <span>{app.name}</span>
                {missing ? (
                  <small>{t('Недоступно', 'Unavailable')}</small>
                ) : duplicate ? (
                  <small>{app.pid}</small>
                ) : null}
              </button>
            )
          })}
          {!apps.length && (
            <p className="audio-sources-status" role="status">
              {available === undefined
                ? t('Загрузка…', 'Loading…')
                : available === null
                  ? t('Не удалось получить список', 'Could not load apps')
                  : t('Нет открытых приложений', 'No open apps')}
            </p>
          )}
        </div>
      </div>
      <div className="audio-sources-footer">
        <div className="audio-source-mic">
          <Mic size={16} />
          <Select
            aria-label={micLabel}
            value={microphone}
            disabled={saving}
            onChange={(event) => setMicrophone(event.target.value)}
          >
            <option value="">{t('Системный по умолчанию', 'System default')}</option>
            <option value="__none__">{t('Не использовать микрофон', 'Do not use microphone')}</option>
            {microphone &&
              microphone !== '__none__' &&
              !devices.some((device) => device.id === microphone) && (
                <option value={microphone} disabled>
                  {t('Устройство недоступно', 'Device unavailable')}
                </option>
              )}
            {devices.map((device) => (
              <option key={device.id} value={device.id}>
                {device.name}
              </option>
            ))}
          </Select>
        </div>
        <button type="button" className="primary" disabled={saving} onClick={() => void apply()}>
          {t('Готово', 'Done')}
        </button>
      </div>
    </>
  )
}

function NoteMicrophone({ micId }: { micId: string }) {
  return (
    <SourcePopover label={t('Выбрать микрофон', 'Choose microphone')} icon={<Mic size={17} />}>
      {(close, titleId) => <MicrophoneOptions micId={micId} close={close} titleId={titleId} />}
    </SourcePopover>
  )
}

function MicrophoneOptions({
  micId,
  close,
  titleId,
}: {
  micId: string
  close: () => void
  titleId: string
}) {
  const [devices, setDevices] = useState<{ id: string; name: string }[] | null>()
  const [saving, setSaving] = useState(false)
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    let active = true
    void call<{ id: string; name: string }[]>({ op: 'microphones' }, () => {}).then((list) => {
      if (active) setDevices(list ?? null)
    })
    return () => {
      active = false
    }
  }, [])

  async function select(id: string) {
    if (id === micId) {
      close()
      return
    }
    setFailed(false)
    setSaving(true)
    const saved = await call<boolean>({ op: 'settings', prefs: { micId: id } }, () => {})
    setSaving(false)
    if (saved) close()
    else setFailed(true)
  }

  const options = [{ id: '', name: t('Системный по умолчанию', 'System default') }, ...(devices ?? [])]
  const missing = micId && devices && !devices.some(({ id }) => id === micId)
  return (
    <>
      <h2 id={titleId}>{t('Выбрать микрофон', 'Choose microphone')}</h2>
      <div className="audio-sources-apps">
        {options.map(({ id, name }) => (
          <button
            key={id}
            type="button"
            className="audio-source-option"
            aria-pressed={micId === id}
            disabled={saving}
            onClick={() => void select(id)}
          >
            <span>{name}</span>
            {micId === id && <Check size={15} />}
          </button>
        ))}
        {missing && (
          <button type="button" className="audio-source-option" aria-pressed="true" disabled>
            <span>{t('Устройство недоступно', 'Device unavailable')}</span>
            <Check size={15} />
          </button>
        )}
      </div>
      {(devices == null || failed) && (
        <p className="audio-sources-status" role="status">
          {failed
            ? t('Не удалось сохранить выбор', 'Could not save your selection')
            : devices === null
              ? t('Не удалось получить список', 'Could not load devices')
              : t('Загрузка…', 'Loading…')}
        </p>
      )}
    </>
  )
}
