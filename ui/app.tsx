import { setUiLanguage, t, translateMessage, uiLanguage } from '../desktop/i18n'
import { shortcutLabel, lockLabel } from './shortcut'
import { ActionMenu, Segments } from './controls'
import { ImportQueueBar } from './import-queue'
import { LanguagePicker } from './language'
import { setupHints } from './hints'
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import {
  Settings as Gear,
  CircleHelp,
  PanelLeft,
  Minus,
  Maximize2,
  ArrowLeft,
  Shrink,
  HardDrive,
  AudioLines,
  Sparkles,
  Mic,
  CalendarDays,
  ListTodo,
  Orbit,
  Cloud,
  CloudCheck,
  CloudAlert,
  RefreshCw,
  LockKeyhole,
  Upload,
  ArrowUpRight,
  Copy,
  CalendarPlus,
  Play,
  Pause,
  LibraryBig,
  X,
  LoaderCircle,
} from 'lucide-react'
import {
  type BootState,
  type SupportPage,
  type Entry,
  type Snapshot,
  transcript,
  visibleSections,
} from '../desktop/domain'
import { topicEnabled, type TopicOccurrence } from '../desktop/objects'
import { Access, Settings, type SettingsTab } from './settings'
import {
  IconButton,
  KindIcon,
  Mark,
  Wave,
  kindName,
  modelNames,
  time,
  stamp,
  act,
  call,
  date,
  compact,
  toast,
  busy,
  useAudioPlayer,
} from './common'
import { RecorderBar } from './recorder'
import './base.css'
import { CalendarView } from './calendar'
import { Detail, ObjectsView, pruneDrafts, TopicEditor } from './detail'
import { TasksView } from './tasks'
import { ModelSetup } from './model-setup'
import './workspace.css'
import { DictationList, DictationDetail } from './dictations'
import { Suggestions } from './suggestions'
import { AssistantBar } from './assistant-bar'
import type { SearchHit } from '../desktop/retrieval'
import { saveTopic } from './topic-actions'
import './library.css'
import { applyAppearance } from './appearance'
import './appearance.css'
import './settings-controls.css'
import './scroll-edges.css'
import { Support } from './support'

const screens = () => ({
  all: t('Все записи', 'All recordings'),
  calendar: t('Календарь', 'Calendar'),
  tasks: t('Задачи', 'Tasks'),
  ...kindName,
  objects: t('Объекты', 'Objects'),
  settings: t('Настройки', 'Settings'),
})
type Page = keyof ReturnType<typeof screens>
const sectionIcons = {
  all: LibraryBig,
  dictation: AudioLines,
  calendar: CalendarDays,
  tasks: ListTodo,
  objects: Orbit,
}
const status = () => ({
  recording: t('Идёт запись', 'Recording'),
  importing: t('Импортируем звук…', 'Importing audio…'),
  processing: t('Расшифровываем…', 'Transcribing…'),
  failed: t('Ошибка обработки', 'Processing failed'),
  pending: t('Ожидает расшифровки', 'Awaiting transcription'),
  ready: '',
})
function DictationTools({ s, settings }: { s: Snapshot; settings: (tab: SettingsTab) => void }) {
  const key = shortcutLabel(s.prefs.hotkey, s.mac)
  const model = s.prefs.dictation
  const installed = s.models.some((item) => item.id === model && item.installed)
  const mic = !s.mac || s.permissions.mic === 'granted' || s.verified.mic
  const listen = s.prefs.listen
  const global = listen && s.permissions.hook
  const recording = s.active?.kind === 'dictation'
  return (
    <section className="dictation-tools">
      <div className="dictation-actions">
        <button
          className="dictation-help"
          onClick={() => settings('shortcuts')}
          data-hint={t('Настроить клавиши диктовки', 'Customize shortcuts')}
        >
          <span>
            {s.mac ? t('Удерживайте', 'Hold') : t('Нажмите', 'Press')} <kbd>{key}</kbd>
          </span>
          <span>
            {s.mac ? (
              <>
                {t('Без рук', 'Hands-free')} <kbd>{key}</kbd> + <kbd>{lockLabel(s.prefs.hotkey)}</kbd>
              </>
            ) : (
              t('Ещё раз для остановки', 'Press again to stop')
            )}
          </span>
        </button>
        {recording ? (
          <button className="primary" onClick={act({ op: 'stop' })}>
            {t('Завершить', 'Finish')}
          </button>
        ) : installed && mic ? (
          <button
            className="primary"
            disabled={!!s.active}
            onClick={act({ op: 'dictate' })}
            data-hint={t(
              'Сохранит текст в диктовках без вставки в другие приложения',
              'Saves to Dictations without pasting into other apps',
            )}
          >
            <Mic size={15} />
            {t('Диктовать здесь', 'Dictate here')}
          </button>
        ) : null}
      </div>
      {(!global || !mic || !installed) && (
        <div className="dictation-fixes">
          {!global && (
            <button className="secondary" onClick={() => settings(listen ? 'access' : 'shortcuts')}>
              {!listen
                ? t('Включить горячую клавишу', 'Enable shortcut')
                : s.permissions.issue === 'input'
                  ? t('Разрешить мониторинг ввода', 'Allow Input Monitoring')
                  : s.mac && !s.permissions.keys
                    ? t('Разрешить универсальный доступ', 'Allow Accessibility')
                    : t('Проверить клавиши', 'Check shortcuts')}
              <ArrowUpRight size={14} />
            </button>
          )}
          {!mic && (
            <button className="secondary" onClick={() => settings('access')}>
              {t('Разрешить микрофон', 'Allow microphone')}
              <ArrowUpRight size={14} />
            </button>
          )}
          {!installed && (
            <button className="secondary" onClick={() => settings('voice')}>
              {t('Скачать ', 'Download ')}
              {modelNames[model]}
              <ArrowUpRight size={14} />
            </button>
          )}
        </div>
      )}
    </section>
  )
}

function List({
  s,
  page,
  open,
  showDay,
  review,
}: {
  s: Snapshot
  page: Page
  open: (id: string) => void
  review: (entry: Entry) => void
  showDay: (day: Date) => void
}) {
  const player = useAudioPlayer()
  const statuses = status()
  const available = new Set(s.media)
  const [playing, play] = useState('')
  const entries = s.entries.filter(
    (e) => !e.objectRecord && e.kind !== 'dictation' && (page === 'all' || page === e.kind),
  )
  function toggle(e: Entry) {
    const audio = player.current!
    if (playing === e.id) {
      audio.pause()
      return
    }
    const src = 'resona-audio://' + e.id + '/mix'
    if (audio.src !== src) audio.src = src
    audio
      .play()
      .then(() => play(e.id))
      .catch(() => {
        if (audio.isConnected && audio.src === src)
          toast(t('Не удалось воспроизвести запись', 'Could not play this recording'))
      })
  }
  return (
    <>
      {entries.length === 0 && (
        <div className="empty">
          <Wave large />
          <h2>
            {page === 'meeting'
              ? t('Встреч пока нет', 'No meetings yet')
              : page === 'note'
                ? t('Заметок пока нет', 'No notes yet')
                : t('Здесь появятся ваши записи', 'Your recordings will appear here')}
          </h2>
          <p>
            {t(
              'Начните запись в боковом меню или перетащите сюда аудиофайл.',
              'Record from the sidebar or drop an audio file here.',
            )}
          </p>
          <button
            className="secondary"
            onClick={act({ op: 'import', kind: page === 'note' ? 'note' : 'meeting' })}
          >
            <Upload />
            {t('Загрузить файл', 'Import file')}
          </button>
        </div>
      )}
      <audio ref={player} onEnded={() => play('')} onPause={() => play('')} />
      {entries.map((e, i) => {
        const preview = (
          e.notes ||
          (e.segments.length
            ? e.segments
                .slice(0, 12)
                .map((s) => s.text)
                .join(' ')
            : translateMessage(e.message || ''))
        ).slice(0, 600)
        const dateLabel = date(e.createdAt)
        return (
          <div key={e.id} className="list-item">
            {(!i || date(entries[i - 1].createdAt) !== dateLabel) && (
              <h2 className="date">
                {dateLabel === date(Date.now()) ? t('Сегодня', 'Today') : dateLabel}
              </h2>
            )}
            <article>
              <button className="text-button" onClick={() => open(e.id)}>
                <strong>{e.title}</strong>
                {preview && <span>{preview}</span>}
              </button>
              <div className="meta">
                {available.has(e.id) && e.status !== 'recording' && e.status !== 'importing' && (
                  <button
                    className="play"
                    aria-label={
                      (playing === e.id
                        ? t('Пауза · ', 'Pause · ')
                        : t('Воспроизвести · ', 'Play · ')) + e.title
                    }
                    onClick={() => toggle(e)}
                  >
                    {playing === e.id ? (
                      <Pause size={13} fill="currentColor" />
                    ) : (
                      <Play size={13} fill="currentColor" />
                    )}
                    {time(e.duration)}
                  </button>
                )}
                <span>{stamp(e.createdAt)}</span>
                <KindIcon kind={e.kind} />
                <ReviewButton entry={e} s={s} review={review} />
                {e.syncConflictOf && <span>{t('Вторая версия', 'Conflict copy')}</span>}
                {(busy(e) || e.status === 'pending' || e.status === 'failed') && (
                  <span className="small-status">
                    {busy(e) && e.id !== s.imports?.entryId && <LoaderCircle className="spin" />}
                    {e.status === 'processing' &&
                    e.id !== s.imports?.entryId &&
                    s.progress[e.id] != null
                      ? t('Расшифровка · ', 'Transcribing · ') + s.progress[e.id] + '%'
                      : statuses[e.status]}
                  </span>
                )}
                <div className="row-tools">
                  <ActionMenu
                    label={t('Действия с записью', 'Recording actions')}
                    items={[
                      {
                        text: t('Открыть запись', 'Open recording'),
                        icon: <ArrowUpRight />,
                        run: () => open(e.id),
                      },
                      ...(s.prefs.showCalendar && e.kind === 'meeting'
                        ? [
                            {
                              text: t('Показать в календаре', 'Show in calendar'),
                              icon: <CalendarPlus />,
                              run: () => showDay(new Date(e.createdAt)),
                            },
                          ]
                        : []),
                      ...(e.notes || e.segments.length
                        ? [
                            {
                              text: t('Копировать текст', 'Copy text'),
                              icon: <Copy />,
                              run: () =>
                                void navigator.clipboard.writeText(e.notes || transcript(e)).then(
                                  () => toast(t('Текст скопирован', 'Text copied')),
                                  () => toast(t('Буфер обмена недоступен', 'Clipboard unavailable')),
                                ),
                            },
                          ]
                        : []),
                    ]}
                  />
                </div>
              </div>
            </article>
          </div>
        )
      })}
    </>
  )
}
function FrameButtons({ setup = false }: { setup?: boolean }) {
  return (
    <div className="frame-buttons">
      <IconButton
        label={setup ? t('Выйти', 'Quit') : t('Скрыть библиотеку', 'Hide library')}
        onClick={act({ op: 'window', action: 'hide' })}
      >
        <X />
      </IconButton>
      <IconButton label={t('Свернуть', 'Minimize')} onClick={act({ op: 'window', action: 'minimize' })}>
        <Minus />
      </IconButton>
      <IconButton
        label={t('Развернуть или восстановить', 'Maximize or restore')}
        onClick={act({ op: 'window', action: 'maximize' })}
      >
        <Maximize2 />
      </IconButton>
    </div>
  )
}
function ProcessingStatus({ s }: { s: Snapshot }) {
  const id = s.queue.find((id) => id !== s.imports?.entryId)
  const analyzing = s.analyzing.filter((id) => id !== s.imports?.entryId).length
  const download = Object.values(s.downloads)[0]
  const text = [
    id && t('Расшифровка', 'Transcribing') + ' ' + (s.progress[id] ?? 0) + '%',
    analyzing > 0 && t('Анализ с ИИ', 'AI analysis') + (analyzing > 1 ? ' · ' + analyzing : ''),
    download != null && t('Загрузка модели', 'Model download') + ' ' + Math.floor(download * 100) + '%',
  ]
    .filter(Boolean)
    .join(' · ')
  if (!text) return null
  return (
    <span className="job-progress" role="status" data-hint={text}>
      <LoaderCircle size={13} className="spin" />
      <span>{text}</span>
    </span>
  )
}
function SyncIndicator({ s }: { s: Snapshot }) {
  const { prefs, lastSync, syncing, syncFailed } = s
  const github = !!prefs.repo && s.keys.token
  const cloudMode = prefs.meeting === 'openai' || prefs.autoIndex
  const fileCount = s.syncText.match(/файлов: (\d+)/)?.[1]
  const time =
    lastSync &&
    new Date(lastSync.time).toLocaleTimeString(uiLanguage() === 'en' ? 'en-GB' : 'ru-RU', {
      hour: '2-digit',
      minute: '2-digit',
    })
  const phase = syncing
    ? 'busy'
    : github && syncFailed
      ? 'failed'
      : github && lastSync
        ? 'done'
        : 'idle'
  function status() {
    if (syncing)
      return {
        Icon: RefreshCw,
        label: t('Синхронизация', 'Syncing'),
        detail: fileCount
          ? t('Файлов · ', 'Files · ') + fileCount
          : s.syncText.startsWith('Сравниваем')
            ? t('Сверяем записи', 'Comparing')
            : s.syncText.startsWith('Сохраняем изменения в')
              ? t('Отправляем', 'Uploading')
              : s.syncText.startsWith('Сохраняем изменения на')
                ? t('Получаем', 'Downloading')
                : 'GitHub',
      }
    if (github && syncFailed)
      return { Icon: CloudAlert, label: t('Ошибка связи', 'Sync failed'), detail: 'GitHub' }
    if (github && lastSync)
      return {
        Icon: CloudCheck,
        label: 'GitHub · ' + time,
        detail: '↓ ' + lastSync.pulled + '   ↑ ' + lastSync.pushed,
      }
    if (github)
      return {
        Icon: Cloud,
        label: 'GitHub',
        detail: prefs.autoSync ? t('Каждые 2 мин', 'Every 2 min') : t('Вручную', 'Manual'),
      }
    if (cloudMode)
      return {
        Icon: Cloud,
        label: t('На устройстве', 'On device'),
        detail: prefs.meeting === 'openai' ? 'OpenAI' : t('Анализ с ИИ', 'AI analysis'),
      }
    return { Icon: LockKeyhole, label: t('На устройстве', 'On device'), detail: '' }
  }
  const { Icon, label, detail } = status()
  let hint = label + (detail ? ' · ' + detail : '')
  if (phase === 'idle') {
    hint = github
      ? prefs.repo + ' · ' + detail
      : t(
          'Записи зашифрованы на этом устройстве. Подключить синхронизацию можно в «Настройки → Синхронизация».',
          'Recordings are encrypted on this device. Enable sync under Settings → Sync.',
        )
  } else if (s.syncText && (syncing || phase !== 'busy')) {
    hint = translateMessage(s.syncText)
  }
  return (
    <span className={'sync-state ' + phase} role="status" aria-live="polite" data-hint={hint}>
      <span key={phase} className="sync-glyph">
        <Icon size={16} className={phase === 'busy' ? 'spin' : ''} />
      </span>
      <span className="sync-label" key={label}>
        <span>{label}</span>
        {detail && <small>{detail}</small>}
      </span>
    </span>
  )
}
function pendingItems(e: Entry, s: Snapshot) {
  return e.kind !== 'dictation' && s.prefs.objectMode !== 'off'
    ? (e.suggestions?.filter((item) => topicEnabled(s.prefs, item)) ?? [])
    : []
}
function ReviewButton({ entry, s, review }: { entry: Entry; s: Snapshot; review: (e: Entry) => void }) {
  const count = pendingItems(entry, s).length
  if (!count) return null
  return (
    <button
      className="review-button"
      disabled={s.analyzing.includes(entry.id)}
      onClick={() => review(entry)}
    >
      <Sparkles size={14} />
      {t('Предложения', 'Suggestions')} · {count}
    </button>
  )
}
function Library({ s }: { s: Snapshot }) {
  const titles = screens()
  const [page, setPage] = useState<Page>(s.setupAccess ? 'settings' : 'all')
  const [tab, setTab] = useState<SettingsTab>('access')
  const [support, setSupport] = useState<SupportPage>()
  useEffect(() => window.resona.onSupport(setSupport), [])
  const [dropping, highlight] = useState(false)
  const dragDepth = useRef(0)
  const [focusRequest, focusSearch] = useState(0)
  const [object, editObject] = useState<TopicOccurrence>()
  const [reviewing, review] = useState<Entry>()
  const deferred = useRef(new Set<string>())
  const [pending] = useState(
    () =>
      new Map(
        s.entries.filter((e) => e.suggestions?.length).map((e) => [e.id, e.suggestions?.[0]?.id]),
      ),
  )
  const [selected, select] = useState({ id: '', at: -1 }),
    [day, setDay] = useState(new Date())
  const [collapsed, fold] = useState(false),
    [drawer, show] = useState(false)
  const scroll = useRef<HTMLDivElement>(null),
    pos = useRef(0)
  const current = s.entries.find((e) => e.id === selected.id)
  function go(p: Page) {
    setPage(p)
    select({ id: '', at: -1 })
    show(false)
    scroll.current?.scrollTo(0, 0)
  }
  function search() {
    if (page === 'settings') go('all')
    else show(false)
    focusSearch((x) => x + 1)
  }
  function follow(hit: SearchHit) {
    const entry = s.entries.find((e) => e.id === hit.id)
    if (!entry) return toast(t('Запись удалена', 'Recording deleted'))
    const topic = entry.objects.find((o) => o.id === hit.objectId)
    if (hit.objectId) {
      if (!topic || !topicEnabled(s.prefs, topic))
        return toast(t('Объект недоступен', 'Item unavailable'))
      editObject({ entry, topic, when: entry.createdAt + topic.at })
    } else {
      if (entry.kind === 'dictation') go('dictation')
      open(entry.id, hit.at)
    }
  }
  useEffect(() => {
    for (const entry of s.entries) {
      if (!entry.suggestions?.length) {
        pending.delete(entry.id)
        deferred.current.delete(entry.id)
        continue
      }
      if (pending.get(entry.id) !== entry.suggestions[0].id) deferred.current.add(entry.id)
      pending.set(entry.id, entry.suggestions[0].id)
    }
    if (
      reviewing ||
      object ||
      s.active ||
      page === 'settings' ||
      document.hidden ||
      document.querySelector('dialog[open]')
    )
      return
    const next = s.entries.find(
      (e) => deferred.current.has(e.id) && !s.analyzing.includes(e.id) && pendingItems(e, s).length,
    )
    if (next) {
      deferred.current.delete(next.id)
      review(next)
    }
  }, [s, page, object, reviewing, pending])
  function settings(t: SettingsTab) {
    setTab(t)
    go('settings')
  }
  useEffect(() => window.resona.onOpenAccess(() => settings('access')), [s.prefs.onboarded])
  function open(id: string, at = -1) {
    pos.current = scroll.current?.scrollTop || 0
    select({ id, at })
    scroll.current?.scrollTo(0, 0)
  }
  function back() {
    select({ id: '', at: -1 })
    requestAnimationFrame(() => scroll.current?.scrollTo(0, pos.current))
  }
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (document.querySelector('.key-entry[aria-pressed=true]')) return
      if (document.querySelector('dialog[open]')) return
      if ((e.metaKey || e.ctrlKey) && e.code === 'KeyK') {
        e.preventDefault()
        search()
      }
      if ((e.metaKey || e.ctrlKey) && e.code === 'Comma') {
        e.preventDefault()
        settings('voice')
      }
      if (e.key === 'Escape') {
        if (drawer) show(false)
        else if (current) back()
        else if (page === 'settings') go('all')
      }
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  })
  useEffect(() => {
    const narrow = matchMedia('(max-width: 780px)')
    const resetDrawer = () => {
      if (!narrow.matches) show(false)
    }
    narrow.addEventListener('change', resetDrawer)
    return () => narrow.removeEventListener('change', resetDrawer)
  }, [])
  const toolbar = () => {
    if (matchMedia('(max-width: 780px)').matches) {
      show(!drawer)
      return
    }
    const el = scroll.current!
    const before = el.getBoundingClientRect()
    fold(!collapsed)
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return
    requestAnimationFrame(() => {
      const after = el.getBoundingClientRect()
      el.animate(
        [
          { transform: 'translateX(' + (before.left - after.left) / 2 + 'px)', opacity: 0.78 },
          { transform: 'translateX(0)', opacity: 1 },
        ],
        { duration: 245, easing: 'cubic-bezier(.22,.8,.26,1)' },
      )
    })
  }
  const inLibrary = page === 'all' || page === 'meeting' || page === 'note'
  const section = inLibrary ? 'all' : page
  const dock = page !== 'settings'
  const inline = !!current && current.kind !== 'dictation'
  const assistant = (
    <AssistantBar s={s} inline={inline} visible={dock} focusRequest={focusRequest} follow={follow} />
  )
  const activity = s.queue.length > 0 || s.analyzing.length > 0
  return (
    <div
      onDragEnter={(event) => {
        if (!event.dataTransfer.types.includes('Files')) return
        event.preventDefault()
        dragDepth.current++
        highlight(true)
      }}
      onDragOver={(event) => {
        if (!event.dataTransfer.types.includes('Files')) return
        event.preventDefault()
        event.dataTransfer.dropEffect = 'copy'
      }}
      onDragLeave={() => {
        dragDepth.current = Math.max(0, dragDepth.current - 1)
        if (!dragDepth.current) highlight(false)
      }}
      onDrop={(event) => {
        dragDepth.current = 0
        highlight(false)
        if (!event.dataTransfer.types.includes('Files')) return
        event.preventDefault()
        const files = Array.from(event.dataTransfer.files)
        const kind = page === 'note' ? 'note' : 'meeting'
        if (!files.length) return
        go(kind === 'note' ? 'note' : 'all')
        void window.resona
          .importDropped(files, kind)
          .catch((error) => toast(translateMessage(error.message.replace(/^.*?Error: /, ''))))
      }}
      className={
        'shell ' +
        (s.prefs.glass ? 'glass ' : '') +
        (collapsed ? 'collapsed ' : '') +
        (drawer ? 'drawer ' : '') +
        (s.mac ? 'mac' : 'windows')
      }
    >
      {dropping && (
        <div className="drop-zone" role="status">
          <Upload />
          {page === 'note'
            ? t('Добавить в заметки', 'Import as notes')
            : t('Добавить во встречи', 'Import as meetings')}
        </div>
      )}
      {drawer && (
        <button
          className="shade"
          aria-label={t('Скрыть меню', 'Hide menu')}
          onClick={() => show(false)}
        />
      )}
      <aside aria-label={t('Библиотека', 'Library')}>
        <div className="aside-nav">
          <div className="chrome">
            {s.mac ? (
              <FrameButtons />
            ) : (
              <div className="wordmark">
                <Mark />
                Resona
              </div>
            )}
            <IconButton label={t('Скрыть панель', 'Hide sidebar')} onClick={toolbar}>
              <PanelLeft />
            </IconButton>
          </div>
          <nav>
            {visibleSections(s.prefs).map((p) => {
              const Icon = sectionIcons[p]
              return (
                <button key={p} aria-pressed={p === section} onClick={() => go(p)}>
                  <Icon />
                  {titles[p]}
                  {p === 'all' && activity && !s.imports?.entryId && <LoaderCircle className="spin" />}
                </button>
              )
            })}
          </nav>
          <div className="aside-end">
            <button onClick={() => settings('access')} aria-pressed={page === 'settings'}>
              <Gear size={18} />
              {t('Настройки', 'Settings')}
            </button>
          </div>
        </div>
        <div className="aside-recorder">
          <RecorderBar s={s} access={() => settings('access')} />
        </div>
      </aside>
      <main className={activity ? 'working' : ''}>
        <div className="toolbar">
          {s.mac && <FrameButtons />}
          <IconButton
            label={t('Показать панель', 'Show sidebar')}
            className={s.active ? 'opener is-recording' : 'opener'}
            onClick={toolbar}
          >
            <PanelLeft />
          </IconButton>
          {current ? (
            <button className="back" onClick={back}>
              <ArrowLeft />
              {titles[page]}
            </button>
          ) : (
            <h1 className="section-title">{titles[section]}</h1>
          )}
          <div className="spacer" />
          {page === 'settings' && (
            <IconButton
              label={t('Помощь и обновления', 'Help and updates')}
              onClick={() => setSupport('help')}
            >
              <CircleHelp />
            </IconButton>
          )}
          {current && <ReviewButton entry={current} s={s} review={review} />}
          <IconButton label={t('Свернуть в панель', 'Collapse to bar')} onClick={act({ op: 'mini' })}>
            <Shrink />
          </IconButton>
          {!s.mac && <FrameButtons />}
        </div>
        <div ref={scroll} className="scroll">
          <div key={current?.id || section} className={'content appear ' + (!dock ? 'no-dock' : '')}>
            {current?.kind === 'dictation' ? (
              <DictationDetail key={current.id} s={s} e={current} back={back} />
            ) : current ? (
              <Detail
                key={current.id}
                dock={assistant}
                e={current}
                s={s}
                at={selected.at}
                back={back}
              />
            ) : page === 'dictation' ? (
              <>
                <DictationTools s={s} settings={settings} />
                <DictationList s={s} open={open} />
              </>
            ) : page === 'settings' ? (
              <Settings
                s={s}
                tab={tab}
                select={(next) => {
                  setTab(next)
                  scroll.current?.scrollTo(0, 0)
                }}
              />
            ) : page === 'calendar' ? (
              <CalendarView s={s} open={open} day={day} setDay={setDay} />
            ) : page === 'tasks' ? (
              <TasksView
                s={s}
                open={open}
                showDay={(date) => {
                  setDay(date)
                  go('calendar')
                }}
              />
            ) : page === 'objects' ? (
              <ObjectsView s={s} open={open} />
            ) : (
              <>
                {inLibrary && (
                  <div className="recording-filters">
                    <Segments<'all' | Entry['kind']>
                      label={t('Тип записи', 'Recording type')}
                      options={[
                        { id: 'all', label: t('Все', 'All') },
                        { id: 'meeting', label: kindName.meeting },
                        { id: 'note', label: kindName.note },
                      ]}
                      value={page}
                      onChange={go}
                    />
                    <button
                      className="import-file secondary"
                      aria-label={t('Импорт', 'Import')}
                      onClick={act({ op: 'import', kind: page === 'note' ? 'note' : 'meeting' })}
                      data-hint={t(
                        'Аудио и голосовые сообщения · WAV, MP3, WebM, OGG, Opus, FLAC…',
                        'Audio and voice messages · WAV, MP3, WebM, OGG, Opus, FLAC…',
                      )}
                    >
                      <Upload />
                      <span>{t('Импорт', 'Import')}</span>
                    </button>
                  </div>
                )}
                <List
                  key={page}
                  showDay={(d) => {
                    setDay(d)
                    go('calendar')
                  }}
                  s={s}
                  page={page}
                  open={open}
                  review={review}
                />
              </>
            )}
          </div>
        </div>
        {support && <Support page={support} mac={s.mac} open={setSupport} />}
        <div id="detail-dock" />
        {!inline && assistant}
        <footer className="status-bar">
          <div className="job-state">
            <ImportQueueBar s={s} setup={() => settings('voice')} />
            <ProcessingStatus s={s} />
          </div>
          <button className="sync-open" onClick={() => settings('github')}>
            <SyncIndicator s={s} />
          </button>
          {s.prefs.repo && s.keys.token && (!s.prefs.encrypted || s.keys.passphrase) && (
            <IconButton
              label={t('Синхронизировать', 'Sync')}
              disabled={s.syncing}
              onClick={act({ op: 'sync' })}
            >
              <RefreshCw size={14} className={s.syncing ? 'spin' : ''} />
            </IconButton>
          )}
        </footer>
        {object && (
          <TopicEditor
            entry={object.entry}
            topic={object.topic}
            prefs={s.prefs}
            entries={s.entries}
            close={() => editObject(undefined)}
            save={async (topic) => !!(await saveTopic(object, topic))}
          />
        )}
        {reviewing && (
          <Suggestions
            entry={{ ...reviewing, suggestions: pendingItems(reviewing, s) }}
            close={() => {
              deferred.current.delete(reviewing.id)
              review(undefined)
            }}
          />
        )}
      </main>
    </div>
  )
}
function applyLanguage(language: Snapshot['prefs']['uiLanguage']) {
  if (uiLanguage() === language && document.documentElement.lang === language) return
  setUiLanguage(language)
  document.documentElement.lang = uiLanguage()
  // Cache only the locale so the unlock screen can display it before safeStorage opens.
  try {
    if (localStorage.getItem('uiLanguage') !== uiLanguage())
      localStorage.setItem('uiLanguage', uiLanguage())
  } catch {}
}
try {
  applyLanguage(localStorage.getItem('uiLanguage') === 'ru' ? 'ru' : 'en')
} catch {}

function SetupFrame({
  mac,
  children,
  onPick,
}: {
  mac: boolean
  children: ReactNode
  onPick?: (language: Snapshot['prefs']['uiLanguage']) => void
}) {
  return (
    <div className={'shell collapsed setup ' + (mac ? 'mac' : 'windows')}>
      <main>
        <div className="toolbar">
          {mac && <FrameButtons setup={!!onPick} />}
          <div className="wordmark">
            <Mark />
            Resona
          </div>
          <div className="spacer" />
          <LanguagePicker toolbar onPick={onPick} />
          {!mac && <FrameButtons setup={!!onPick} />}
        </div>
        <div className="scroll center">
          <div className="content no-dock appear">{children}</div>
        </div>
      </main>
    </div>
  )
}
function Welcome({
  s,
  finish,
}: {
  s: Extract<BootState, { phase: 'setup' }> | Snapshot
  finish: (skip: boolean) => void
}) {
  const [permissions, showPermissions] = useState(false)
  if (permissions || ('phase' in s && s.resumeAccess))
    return <Access s={s} done={() => finish(false)} />
  return (
    <div className="welcome intro">
      <Mark />
      <h1>{t('Добро пожаловать в Resona', 'Welcome to Resona')}</h1>
      <div className="intro-facts">
        <span>
          <AudioLines />
          {t('Встречи без ботов и голосовые заметки', 'Meetings without bots and voice notes')}
        </span>
        <span>
          <Mic />
          {t('Диктовка в любом приложении', 'Dictation in any app')}
        </span>
      </div>
      <div className="intro-facts">
        <span>
          <HardDrive />
          {t('Расшифровка на устройстве', 'On-device transcription')}
        </span>
        <span>
          <LockKeyhole />
          {t('Зашифрованная библиотека', 'Encrypted library')}
        </span>
      </div>
      <div className="setup-actions">
        <button className="secondary" onClick={() => finish(true)}>
          {t('Пропустить всё', 'Skip setup')}
        </button>
        <button
          className="primary"
          onClick={() => {
            if ('phase' in s) void call({ op: 'setupAccess', language: uiLanguage() })
            else showPermissions(true)
          }}
        >
          {t('Настроить', 'Set up')}
        </button>
      </div>
    </div>
  )
}
function Opening() {
  const [boot, setBoot] = useState<BootState>()
  const [language, changeLanguage] = useState<Snapshot['prefs']['uiLanguage']>()
  useEffect(() => {
    const off = window.resona.onBoot(setBoot)
    void call<BootState>({ op: 'boot' }).then((value) => {
      if (value) setBoot((current) => current ?? value)
    })
    return off
  }, [])
  const needsKey = boot?.phase === 'opening' && !boot.error
  useEffect(() => {
    if (!needsKey) return
    // Paint the explanation before macOS can put its Keychain dialog over this window.
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => void call({ op: 'unlock' }))
    })
    return () => cancelAnimationFrame(frame)
  }, [needsKey])
  if (!boot) return null
  if (!language) applyLanguage(boot.language)
  if (boot.phase !== 'opening') {
    const open = (skip: boolean) =>
      void call({ op: 'initialize', language: language ?? boot.language, skip })
    return (
      <SetupFrame
        mac={boot.mac}
        onPick={(value) => {
          applyLanguage(value)
          changeLanguage(value)
          if (boot.phase === 'setup' && boot.resumeAccess)
            void call({ op: 'setupAccess', language: value })
        }}
      >
        {boot.phase === 'locked' ? (
          <div className="welcome locked-library">
            <h1>{t('Библиотека закрыта', 'Library locked')}</h1>
            <p role="status">
              {t(
                'Для записи, диктовки и синхронизации откройте библиотеку. Разрешения и звук можно проверить сейчас.',
                'Unlock the library to record, dictate and sync. You can still check permissions and audio.',
              )}
            </p>
            <Access s={boot} />
            <div className="setup-actions">
              <button className="secondary" onClick={act({ op: 'quit' })}>
                {t('Выйти', 'Quit')}
              </button>
              <button className="primary" onClick={() => open(false)}>
                {t('Открыть библиотеку', 'Unlock library')}
              </button>
            </div>
          </div>
        ) : (
          <Welcome s={boot} finish={open} />
        )}
      </SetupFrame>
    )
  }
  const { error } = boot
  return (
    <div className="opening" data-unlocking={needsKey}>
      <Mark />
      <h2>
        {error
          ? t('Не удалось открыть библиотеку', 'Could not open the library')
          : t('Открываем библиотеку', 'Opening the library')}
      </h2>
      <p>
        {translateMessage(error) ||
          (boot.mac
            ? t(
                'Доступ к Связке ключей нужен, чтобы расшифровать записи, тексты и настройки на этом Mac. Пароль проверяет macOS. Resona его не видит.',
                'Resona needs Keychain access to decrypt your recordings, transcripts and settings on this Mac. Only macOS sees your password.',
              )
            : t(
                'Ждём доступа к защищённому хранилищу Windows.',
                'Waiting for access to secure storage in Windows.',
              ))}
      </p>
      <div className="actions">
        <button className="secondary" onClick={act({ op: 'quit' })}>
          {t('Выйти', 'Quit')}
        </button>
        {error && (
          <button className="primary" onClick={act({ op: 'restart' })}>
            {t('Перезапустить', 'Restart')}
          </button>
        )}
      </div>
    </div>
  )
}
function App() {
  const [s, set] = useState<Snapshot>(),
    [message, notify] = useState('')
  useEffect(() => {
    const receive = (next: Snapshot) => {
      applyAppearance(next.prefs)
      applyLanguage(next.prefs.uiLanguage)
      if (!compact) pruneDrafts(next.entries)
      set(next)
    }
    const cleanup = window.resona.onState(receive)
    const downloadOff = window.resona.onDownloads(({ downloads, downloadSpeeds }) =>
      set((old) => (old ? { ...old, downloads, downloadSpeeds } : old)),
    )
    const progressOff = window.resona.onProgress((progress) =>
      set((old) => (old ? { ...old, progress } : old)),
    )
    void call<Snapshot>({ op: 'snapshot' }).then((value) => {
      if (value) receive(value)
    })
    function show(e: Event) {
      notify((e as CustomEvent).detail)
    }
    window.addEventListener('toast', show)
    return () => {
      cleanup()
      downloadOff()
      progressOff()
      window.removeEventListener('toast', show)
    }
  }, [])
  useEffect(() => {
    if (!message && !s?.notice) return
    const timeout = setTimeout(
      () => {
        notify('')
        if (s?.notice) void call({ op: 'dismiss' })
      },
      message && message.length <= 46 ? 2600 : 6000,
    )
    return () => clearTimeout(timeout)
  }, [message, s?.notice])
  if (!s && compact) return null
  const feedback = message || translateMessage(s?.notice || '')
  return (
    <>
      {!s ? (
        <Opening />
      ) : compact ? (
        <RecorderBar s={s} access={act({ op: 'library', access: true })} />
      ) : !s.prefs.onboarded ? (
        <SetupFrame mac={s.mac}>
          <Welcome
            s={s}
            finish={(skip) =>
              void call({
                op: 'settings',
                prefs: {
                  onboarded: true,
                  modelsReviewed: skip,
                },
              })
            }
          />
        </SetupFrame>
      ) : !s.prefs.modelsReviewed ? (
        <SetupFrame mac={s.mac}>
          <ModelSetup s={s} />
        </SetupFrame>
      ) : (
        <Library s={s} />
      )}
      {feedback && (
        <button
          role="status"
          className="toast"
          onClick={() => {
            notify('')
            void call({ op: 'dismiss' })
          }}
        >
          <span>{feedback}</span>
          <X size={14} />
        </button>
      )}
    </>
  )
}
function visibility() {
  document.documentElement.classList.toggle('hidden-window', document.hidden)
}
document.addEventListener('visibilitychange', visibility)
visibility()
if (compact) document.documentElement.classList.add('mini')
// Keep form validation inside the app, including fields in modal dialogs.
document.addEventListener(
  'invalid',
  (event) => {
    event.preventDefault()
    const field = event.target as HTMLInputElement
    const form = field.closest('form')
    if (!form || form.querySelector(':invalid') === field) {
      const error = field.validity.customError
        ? field.validationMessage
        : t('Заполните поле', 'Complete this field')
      field.focus({ preventScroll: true })
      if (form) {
        let message = form.querySelector<HTMLElement>('[data-validation]')
        if (!message) {
          message = document.createElement('p')
          message.dataset.validation = ''
          message.className = 'failed'
          message.setAttribute('role', 'alert')
          form.append(message)
        }
        message.textContent = error
        form.addEventListener('input', () => message?.remove(), { once: true })
      } else toast(error)
    }
  },
  true,
)
setupHints()
createRoot(document.getElementById('root')!).render(<App />)
