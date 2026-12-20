import { mergeChanges, type EntryChanges } from '../desktop/library-updates'
import { BetaBadge } from './beta-badge'
import { engineLabel } from '../speech/backend'
import { noSpeechMessage } from '../desktop/domain'
import { UnlockLibrary } from './library-encryption'
import { Spinner } from './spinner'
import { setUiLanguage, t, translateMessage, uiLanguage } from '../desktop/i18n'
import { Vocabulary } from './vocabulary'
import { shortcutLabel } from './shortcut'
import { ActionMenu, Segments } from './controls'
import { ImportQueueBar } from './import-queue'
import { LanguagePicker } from './language'
import { setupHints } from './hints'
import { observeMenuBlur } from './floating-surfaces'
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import {
  Settings as Gear,
  CircleHelp,
  Minus,
  Maximize2,
  ArrowLeft,
  Minimize2,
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
  LockKeyholeOpen,
  Upload,
  ArrowUpRight,
  Copy,
  CalendarPlus,
  BookA,
  LibraryBig,
  X,
} from 'lucide-react'
import {
  type BootState,
  type WindowState,
  type SupportPage,
  type Entry,
  type Channel,
  type Snapshot,
  transcript,
  visibleSections,
  sectionFlags,
  type LibrarySection,
  onboardingFeatures,
  recordingEnabled,
} from '../desktop/domain'
import { topicEnabled, type TopicOccurrence } from '../desktop/objects'
import { Access, Settings, type SettingsTab } from './settings'
import {
  IconButton,
  KindIcon,
  Mark,
  Wave,
  kindName,
  time,
  stamp,
  act,
  call,
  date,
  compact,
  toast,
  busy,
  useAudioPlayer,
  PlaybackButton,
} from './common'
import { RecorderBar } from './recorder'
import './base.css'
import { CalendarView } from './calendar'
import {
  Detail,
  ObjectsView,
  pruneDrafts,
  TopicEditor,
  type ObjectPath,
  type DetailNavigation,
} from './detail'
import { useBrowserNavigation } from './navigation'
import { TasksView } from './tasks'
import { ModelSetup } from './model-setup'
import { AccessGuide } from './access-guide'
import { rememberGuide, resumeGuide, type GuideLocation } from './setup-guide'
import './workspace.css'
import { DictationList, DictationDetail } from './dictations'
import { recordingDescription } from '../desktop/recording-description'
import { SearchResults } from './search-results'
import { pendingItems } from './suggestions'
import { AssistantBar, type AssistantHandle } from './assistant-bar'
import type { SearchHit } from '../desktop/retrieval'
import { saveTopic } from './topic-actions'
import './library.css'
import { applyAppearance } from './appearance'
import './appearance.css'
import './settings-controls.css'
import './scroll-edges.css'
import './glass-checkbox.css'
import { Support, WhatsNew } from './support'
import { hasSearchableRecordings, recordingFilters, resolveRecordingFilter } from './library-filters'

const screens = () => ({
  search: t('Результаты поиска', 'Search results'),
  vocabulary: t('Словарь', 'Dictionary'),
  all: t('Все записи', 'All recordings'),
  summaries: t('Выжимки', 'Summaries'),
  calendar: t('Календарь', 'Calendar'),
  tasks: t('Задачи', 'Tasks'),
  ...kindName,
  objects: t('Объекты', 'Objects'),
  settings: t('Настройки', 'Settings'),
})
type Page = keyof ReturnType<typeof screens>
const sectionIcons = {
  all: LibraryBig,
  vocabulary: BookA,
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
function DictationTools({
  s,
  settings,
  setup,
}: {
  s: Snapshot
  settings: (tab: SettingsTab) => void
  setup: () => void
}) {
  const empty = !s.entries.some((e) => e.kind === 'dictation' && !e.deleted && e.status !== 'recording')
  const key = shortcutLabel(s.prefs.hotkey, s.mac)
  const model = s.prefs.dictation
  const installed = s.models.some((item) => item.id === model && item.installed)
  const mic = !s.mac || s.permissions.mic === 'granted' || s.verified.mic
  const listen = s.prefs.listen
  const needsShortcut = !s.permissions.shortcutsReserved && !(listen && s.permissions.hook)
  const needsSetup = needsShortcut || !mic || !installed
  const recording = s.dictationId
  const unavailable = s.active?.paused
    ? t('Сначала возобновите запись', 'Resume the recording first')
    : s.active?.hasMic === false
      ? t('Встреча записывается без микрофона', 'This meeting is recording without a microphone')
      : undefined
  return (
    <section className={empty ? 'empty dictation-empty' : 'dictation-tools'}>
      {empty && (
        <>
          <Wave large />
          <h2>
            {recording
              ? t('Говорите…', 'Listening…')
              : t('Здесь появятся ваши диктовки', 'Your dictations will appear here')}
          </h2>
          <p>
            {recording
              ? t(
                  'Когда закончите, нажмите «Завершить диктовку».',
                  'Click Finish dictation when you’re done.',
                )
              : needsSetup
                ? t(
                    'Проверьте микрофон, настройте клавиши и попробуйте продиктовать первую фразу.',
                    'Check your microphone, set up shortcuts and try your first dictation.',
                  )
                : t(
                    'Надиктуйте пару фраз. Здесь можно будет прослушать запись и скопировать текст.',
                    'Dictate a few words. You can play back the recording and copy the text here.',
                  )}
          </p>
        </>
      )}
      <div className="dictation-actions">
        {needsSetup ? null : s.permissions.shortcutsReserved ? (
          !empty && <span>{t('Диктовка в Resona Test', 'Dictation in Resona Test')}</span>
        ) : (
          <button
            className="dictation-help"
            onClick={() => settings('access')}
            data-hint={t('Настроить клавиши диктовки', 'Customize shortcuts')}
          >
            <span>
              {t('Удерживайте', 'Hold')} <kbd>{key}</kbd>
            </span>
            <span>
              {t('Без рук', 'Hands-free')} <kbd>{shortcutLabel(s.prefs.handsFreeHotkey, s.mac)}</kbd>
            </span>
          </button>
        )}
        {recording ? (
          <button className="primary" onClick={act({ op: 'stopDictation', id: recording })}>
            {t('Завершить диктовку', 'Finish dictation')}
          </button>
        ) : installed && mic ? (
          <button
            className="primary"
            disabled={!!unavailable}
            onClick={act({ op: 'dictate' })}
            data-hint={
              unavailable ??
              t(
                'Сохранит текст в диктовках без вставки в другие приложения',
                'Saves to Dictations without pasting into other apps',
              )
            }
          >
            <Mic size={15} />
            {t('Диктовать здесь', 'Dictate here')}
          </button>
        ) : null}
      </div>
      {!recording && (needsSetup || empty) && (
        <div className="dictation-fixes">
          <button
            className={needsSetup && !(installed && mic) ? 'primary' : 'secondary'}
            onClick={setup}
          >
            {t('Настроить по шагам', 'Step-by-step setup')}
          </button>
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
  const kind = importKind(s, page)
  const available = new Set(s.media)
  const [playing, play] = useState('')
  const entries = s.entries.filter(
    (e) =>
      !e.deleted &&
      !e.objectRecord &&
      e.kind !== 'dictation' &&
      (page === 'all' || (page === 'summaries' ? !!e.dayKey : page === e.kind && !e.dayKey)),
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
      {entries.length === 0 && page === 'summaries' ? (
        <div className="empty">
          <CalendarDays size={28} />
          <h2>{t('Выжимок пока нет', 'No summaries yet')}</h2>
          <p>
            {t(
              'Создайте выжимку дня в календаре или включите расписание в настройках ИИ.',
              'Create a daily summary in Calendar or set a schedule in Analysis settings.',
            )}
          </p>
          {s.prefs.showCalendar && (
            <button className="secondary" onClick={() => showDay(new Date())}>
              {t('Открыть календарь', 'Open calendar')}
            </button>
          )}
        </div>
      ) : (
        entries.length === 0 && (
          <div className="empty">
            <Wave large />
            <h2>
              {page === 'meeting'
                ? t('Встреч пока нет', 'No meetings yet')
                : page === 'note'
                  ? t('Заметок пока нет', 'No notes yet')
                  : t('Здесь появятся ваши записи', 'Your recordings will appear here')}
            </h2>
            {kind && (
              <>
                {' '}
                <p>
                  {t(
                    'Начните запись в боковом меню или перетащите сюда аудиофайл.',
                    'Record from the sidebar or drop an audio file here.',
                  )}
                </p>
                <button className="secondary" onClick={act({ op: 'import', kind })}>
                  <Upload />
                  {t('Загрузить файл', 'Import file')}
                </button>
              </>
            )}
          </div>
        )
      )}
      <audio ref={player} onEnded={() => play('')} onPause={() => play('')} />
      {entries.map((e, i) => {
        const preview = recordingDescription(e)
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
                {preview && <span className="recording-description">{preview}</span>}
              </button>
              <div className="meta">
                {available.has(e.id) && e.status !== 'recording' && e.status !== 'importing' && (
                  <PlaybackButton
                    playing={playing === e.id}
                    label={
                      (playing === e.id
                        ? t('Пауза · ', 'Pause · ')
                        : t('Воспроизвести · ', 'Play · ')) + e.title
                    }
                    onClick={() => toggle(e)}
                  >
                    {time(e.duration)}
                  </PlaybackButton>
                )}
                <span>{stamp(e.createdAt)}</span>
                <KindIcon entry={e} />
                {!!e.summarySources?.length && (
                  <span>
                    {t('Встреч', 'Meetings')} · {e.summarySources.length}
                  </span>
                )}
                <ReviewButton entry={e} s={s} review={review} />
                {e.syncConflictOf && <span>{t('Вторая версия', 'Conflict copy')}</span>}
                {(busy(e) || e.status === 'pending' || e.status === 'failed') && (
                  <span className="small-status">
                    {busy(e) && e.id !== s.imports?.entryId && <Spinner />}
                    {e.status === 'processing' &&
                    e.id !== s.imports?.entryId &&
                    s.progress[e.id] != null
                      ? t('Расшифровка · ', 'Transcribing · ') + s.progress[e.id] + '%'
                      : e.status === 'failed' && e.message === noSpeechMessage
                        ? t('Речь не найдена', 'No speech detected')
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
                      ...(s.prefs.showCalendar && (e.kind === 'meeting' || e.dayKey)
                        ? [
                            {
                              text: t('Показать в календаре', 'Show in calendar'),
                              icon: <CalendarPlus />,
                              run: () =>
                                showDay(new Date(e.dayKey ? e.dayKey + 'T12:00:00' : e.createdAt)),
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
function SidebarIcon() {
  // A single silhouette keeps the divider inside the frame at fractional display scales.
  return (
    <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="currentColor">
      <path
        fillRule="evenodd"
        d="M3.25 1h9.5A2.25 2.25 0 0 1 15 3.25v9.5A2.25 2.25 0 0 1 12.75 15h-9.5A2.25 2.25 0 0 1 1 12.75v-9.5A2.25 2.25 0 0 1 3.25 1Z
           M3.25 2.25h2v11.5h-2a1 1 0 0 1-1-1v-9.5a1 1 0 0 1 1-1Z
           M6.5 2.25h6.25a1 1 0 0 1 1 1v9.5a1 1 0 0 1-1 1H6.5Z"
      />
    </svg>
  )
}
function FrameButtons({ setup = false, quit = false }: { setup?: boolean; quit?: boolean }) {
  return (
    <div className="frame-buttons">
      <IconButton
        label={
          setup || quit ? t('Выйти из Resona', 'Quit Resona') : t('Скрыть библиотеку', 'Hide library')
        }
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
  const analyzing = s.analyzing.filter((id) => id !== s.imports?.entryId)
  const device = id ? s.transcriptionDevices?.[id] : undefined
  const stage = device?.stage
  const label =
    stage === 'preparing'
      ? t('Подготовка звука', 'Preparing audio')
      : stage === 'speech'
        ? t('Поиск речи', 'Detecting speech')
        : stage === 'speakers'
          ? t('Разделение реплик', 'Separating voices')
          : t('Расшифровка', 'Transcribing')
  const compute = device && !stage ? (device.gpu ? engineLabel(device) + ' + CPU' : 'CPU') : ''
  const download = Object.values(s.downloads)[0]
  type Job = { text: string; id?: string; phase?: 'transcribing' | 'analyzing' }
  const jobs: Job[] = [
    ...(id
      ? [
          {
            id,
            phase: 'transcribing' as const,
            text: label + ' ' + (s.progress[id] ?? 0) + '%' + (compute ? ' · ' + compute : ''),
          },
        ]
      : []),
    ...analyzing.map((id) => ({
      id,
      phase: 'analyzing' as const,
      text: t('Анализ с ИИ', 'AI analysis'),
    })),
    ...(s.summarizing ? [{ text: t('Готовим выжимку', 'Preparing summary') }] : []),
    ...(download != null
      ? [{ text: t('Загрузка модели', 'Model download') + ' ' + Math.floor(download * 100) + '%' }]
      : []),
  ]
  const title = (job: Job) => s.entries.find((entry) => entry.id === job.id)?.title
  const describe = (job: Job) =>
    [
      job.text,
      job.phase === 'transcribing' && device && !stage && device.device,
      job.phase === 'transcribing' &&
        device?.fallback &&
        (device.fallback === 'cuda'
          ? t('CUDA недоступна, используем резервный режим', 'CUDA unavailable, using fallback')
          : device.fallback === 'unavailable'
            ? t('Видеокарта недоступна', 'No compatible GPU available')
            : t('Vulkan не ответил, продолжаем на CPU', 'Vulkan failed, continuing on CPU')),
      title(job),
    ]
      .filter(Boolean)
      .join(' · ')
  const hint = jobs.map(describe).join('\n')
  if (!jobs.length) return null
  return (
    <span className="job-progress">
      {jobs.slice(0, 2).map((job, index) => {
        const stopLabel = [
          job.phase === 'transcribing'
            ? t('Остановить расшифровку', 'Stop transcription')
            : t('Остановить анализ', 'Stop analysis'),
          title(job),
        ]
          .filter(Boolean)
          .join(': ')
        return (
          <span className="processing-job" key={job.id ? job.phase + ':' + job.id : index}>
            {!job.phase && <Spinner size={13} />}
            <span className="processing-label" role="status" data-hint={describe(job)}>
              {job.text}
            </span>
            {job.id && job.phase && (
              <button
                type="button"
                className="processing-stop"
                aria-label={stopLabel}
                data-hint={stopLabel}
                onClick={act({ op: 'cancelJob', id: job.id, phase: job.phase })}
              >
                <Spinner size={13} />
                <span className="processing-stop-square" aria-hidden="true" />
              </button>
            )}
          </span>
        )
      })}
      {jobs.length > 2 && (
        <span className="processing-more processing-more-wide" data-hint={hint}>
          +{jobs.length - 2}
        </span>
      )}
      {jobs.length > 1 && (
        <span className="processing-more processing-more-narrow" data-hint={hint}>
          +{jobs.length - 1}
        </span>
      )}
    </span>
  )
}
function SyncIndicator({ s }: { s: Snapshot }) {
  const { prefs, lastSync, syncing, syncFailed } = s
  const github = !!prefs.repo && s.keys.token
  const service = prefs.syncProvider === 'cloudflare' ? 'Cloudflare' : 'GitHub'
  const localEncrypted = s.libraryProtection !== 'plain'
  const local = s.originalLibrary
    ? t('Основная Resona', 'Original Resona')
    : t('На устройстве', 'On device')
  const encrypted = github ? prefs.encrypted : localEncrypted
  const protection = encrypted ? t('Зашифровано', 'Encrypted') : t('Без шифрования', 'Unencrypted')
  const StorageLock = encrypted ? LockKeyhole : LockKeyholeOpen
  const progress = t('Синхронизация', 'Syncing')
  const label = github ? service : syncing ? progress : local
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
        Icon: Spinner,
        detail: fileCount
          ? t('Файлов · ', 'Files · ') + fileCount
          : s.syncText.startsWith('Сравниваем')
            ? t('Сверяем записи', 'Comparing')
            : s.syncText.startsWith('Сохраняем изменения в')
              ? t('Отправляем', 'Uploading')
              : s.syncText.startsWith('Сохраняем изменения на')
                ? t('Получаем', 'Downloading')
                : github
                  ? progress
                  : progress,
      }
    if (github && syncFailed) return { Icon: CloudAlert, detail: t('Ошибка связи', 'Sync failed') }
    if (github && lastSync)
      return {
        Icon: CloudCheck,
        detail: '↓ ' + lastSync.pulled + '   ↑ ' + lastSync.pushed,
      }
    if (github)
      return {
        Icon: Cloud,
        detail: prefs.autoSync
          ? prefs.syncMinutes === 1440
            ? t('Ежедневно', 'Daily')
            : t(`Каждые ${prefs.syncMinutes} мин`, `Every ${prefs.syncMinutes} min`)
          : t('Вручную', 'Manual'),
      }
    return {
      Icon: HardDrive,
      detail: s.previewLibrary ? t('Правки в Test', 'Edits in Test') : protection,
    }
  }
  const { Icon, detail } = status()
  const details = [(github ? service + ' · ' + prefs.repo : local) + ' · ' + protection]
  if (github) {
    if (phase === 'done') details.push(t('Последний обмен', 'Last sync') + ' · ' + time)
    if (s.syncText && phase === 'busy') details.push(progress)
    if (s.syncText && phase === 'failed') details.push(detail)
    details.push(s.syncText ? translateMessage(s.syncText) : detail)
  } else if (syncing) {
    details.push(translateMessage(s.syncText) || label)
  } else {
    details.push(t('Синхронизация не подключена.', 'Sync is not connected.'))
  }
  if (prefs.meeting === 'openai')
    details.push(t('Расшифровка через OpenAI.', 'Transcription via OpenAI.'))
  if (prefs.dictationCleanup)
    details.push(
      t(
        'Текст диктовки отправляется провайдеру для правки.',
        'Dictated text is sent to your provider for cleanup.',
      ),
    )
  if (prefs.autoIndex) details.push(t('Включён анализ с ИИ.', 'AI analysis is on.'))
  const hint = details.join('\n')
  return (
    <span className={'sync-state ' + phase} role="status" aria-label={hint} data-hint={hint}>
      <span key={phase} className="sync-glyph" aria-hidden>
        <Icon size={16} />
      </span>
      <span className="sync-label" key={label}>
        <span>{label}</span>
        <StorageLock size={13} aria-hidden />
        {phase === 'done' && <span>· {time}</span>}
        {detail && <small>{detail}</small>}
      </span>
    </span>
  )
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
function importKind(s: Snapshot, page: Page) {
  const preferred = page === 'note' ? 'note' : 'meeting'
  if (recordingEnabled(s.prefs, preferred)) return preferred
  if (page === 'all' && s.prefs.voiceNotesEnabled) return 'note'
}

type Selection = {
  id: string
  at: number
  review?: boolean
  channel?: Channel
  objects?: ObjectPath
  sourceTopicId?: string
  section?: 'notes' | 'transcript'
}
type Visit = { page: Page; tab: SettingsTab; selection: Selection; top: number; query: string }
function Library({ s }: { s: Snapshot }) {
  const titles = screens()
  const filters = useMemo(() => recordingFilters(s.entries), [s.entries])
  const hasRecordings =
    filters.length > 0 ||
    hasSearchableRecordings(s.entries) ||
    s.entries.some(
      (e) => !e.deleted && e.objectRecord && e.objects.some((o) => topicEnabled(s.prefs, o)),
    )
  const [chooseAgain, setChooseAgain] = useState(false)
  const [guide, showGuide] = useState<GuideLocation | undefined>(() => resumeGuide(s))
  const [requestedPage, setPage] = useState<Page>(
    guide?.goal === 'dictation' && s.prefs.showDictations
      ? 'dictation'
      : s.setupAccess
        ? 'settings'
        : 'all',
  )
  const availablePages = visibleSections(s.prefs)
  const page =
    requestedPage in sectionFlags && !availablePages.includes(requestedPage as LibrarySection)
      ? 'all'
      : resolveRecordingFilter(requestedPage, filters)
  const uploadKind = importKind(s, page)
  const canRecord = s.prefs.meetingsEnabled || s.prefs.voiceNotesEnabled
  useEffect(() => {
    // Keep "All" as the intent when only one tab exists. The first entry
    // of a new kind must appear without making the user change filters.
    if (requestedPage !== 'all' && requestedPage !== page) setPage('all')
  }, [page, requestedPage])
  const [tab, setTab] = useState<SettingsTab>('access')
  const [support, setSupport] = useState<SupportPage | { notes: string }>()
  useEffect(() => window.resona.onSupport(setSupport), [])
  useEffect(() => {
    if (guide) return
    void call<string>({ op: 'updates', action: 'whatsNew' }).then((notes) => {
      if (notes) setSupport((current) => current ?? { notes })
    })
  }, [])
  const [dropping, highlight] = useState(false)
  const dragDepth = useRef(0)
  const [focusRequest, focusSearch] = useState(0)
  const [searchQuery, setSearchQuery] = useState('')
  const [object, editObject] = useState<TopicOccurrence>()
  const [selected, select] = useState<Selection>({ id: '', at: -1 }),
    [day, setDay] = useState(new Date())
  const [collapsed, fold] = useState(false),
    [drawer, show] = useState(false)
  const liveId = s.active?.kind !== 'dictation' ? s.active?.entryId : undefined
  const restorePanel = useRef<'drawer' | 'collapsed' | undefined>(undefined)
  useEffect(() => {
    if (liveId) {
      if (matchMedia('(max-width: 780px)').matches) {
        if (!drawer) {
          restorePanel.current = 'drawer'
          show(true)
        }
      } else if (collapsed) {
        restorePanel.current = 'collapsed'
        fold(false)
      }
    } else {
      if (restorePanel.current === 'drawer') show(false)
      if (restorePanel.current === 'collapsed') fold(true)
      restorePanel.current = undefined
    }
  }, [liveId])
  const scroll = useRef<HTMLDivElement>(null)
  const detail = useRef<DetailNavigation>(null)
  const assistantHandle = useRef<AssistantHandle>(null)
  const past = useRef<Visit[]>([])
  const future = useRef<Visit[]>([])
  const current = s.entries.find((e) => e.id === selected.id)
  function visit(objects?: ObjectPath): Visit {
    return {
      page: requestedPage,
      query: searchQuery,
      tab,
      selection: current ? selected : { id: '', at: -1, objects },
      top: scroll.current?.scrollTop ?? 0,
    }
  }
  function remember(objects?: ObjectPath) {
    past.current.push(visit(objects))
    if (past.current.length > 64) past.current.shift()
    future.current = []
  }
  function go(p: Page) {
    if (resolveRecordingFilter(p, filters) !== page || current) remember()
    setPage(p)
    select({ id: '', at: -1 })
    show(false)
    scroll.current?.scrollTo(0, 0)
  }
  function search() {
    if (!hasRecordings) return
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
      open(
        entry.id,
        hit.at,
        false,
        undefined,
        undefined,
        undefined,
        hit.field === 'notes' || hit.field === 'recordingNotes' ? 'notes' : undefined,
      )
      if (entry.kind === 'dictation') setPage('dictation')
    }
  }
  function showSearch(query: string) {
    if (!query.trim()) return
    remember()
    setSearchQuery(query.trim())
    setPage('search')
    select({ id: '', at: -1 })
    show(false)
    scroll.current?.scrollTo(0, 0)
  }
  function settings(t: SettingsTab) {
    setTab(t)
    go('settings')
  }
  useEffect(() => window.resona.onOpenAccess(() => settings('access')), [s.prefs.onboarded])
  function open(
    id: string,
    at = -1,
    review = false,
    channel?: Channel,
    path?: ObjectPath,
    sourceTopicId?: string,
    section?: 'notes' | 'transcript',
  ) {
    remember(path)
    select({ id, at, review, channel, sourceTopicId, section })
    scroll.current?.scrollTo(0, 0)
  }
  function navigate(step: 'back' | 'forward') {
    if (drawer) return show(false)
    if (detail.current?.[step]()) return
    const stack = step === 'back' ? past : future
    const opposite = step === 'back' ? future : past
    while (stack.current.length) {
      const target = stack.current.pop()!
      if (target.selection.id && !s.entries.some((e) => e.id === target.selection.id)) continue
      if (target.page in sectionFlags && !availablePages.includes(target.page as LibrarySection))
        continue
      opposite.current.push(visit())
      setPage(target.page)
      setSearchQuery(target.query)
      setTab(target.tab)
      select(target.selection)
      if (target.selection.at < 0) requestAnimationFrame(() => scroll.current?.scrollTo(0, target.top))
      return
    }
    if (step === 'back' && current) select({ id: '', at: -1 })
  }
  useBrowserNavigation(navigate)
  function back() {
    navigate('back')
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
    restorePanel.current = undefined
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
  const inLibrary = page === 'all' || page === 'meeting' || page === 'note' || page === 'summaries'
  const section = inLibrary ? 'all' : page
  const dock = page !== 'settings' && hasRecordings
  const assistant = (
    <div className="workspace-dock">
      <AssistantBar
        s={s}
        visible={dock}
        focusRequest={focusRequest}
        follow={follow}
        openCreatedFile={(entry) => {
          const current = s.entries.find((item) => item.id === entry.id) ?? entry
          if (current.deleted) return toast(t('Файл удалён', 'File deleted'))
          const topic = current.objects.find((item) => item.type === 'file' && item.file)
          if (topic) editObject({ entry: current, topic, when: current.createdAt + topic.at })
        }}
        searchAll={showSearch}
        handle={assistantHandle}
        applyNoteEdit={(request, result) => detail.current?.applyNoteEdit(request, result) ?? false}
      />
      <div id="suggestions-actions" />
      <div id="graph-actions" />
    </div>
  )
  if (chooseAgain || guide?.welcome) {
    return (
      <SetupFrame mac={s.mac} testBuild={s.testBuild}>
        {chooseAgain ? (
          <Welcome
            s={s}
            finish={async (_skip, goal) => {
              if (goal) await call({ op: 'settings', prefs: onboardingFeatures(goal) })
              const choice = resumeGuide(s)
              showGuide(choice)
              setChooseAgain(false)
              go(choice?.goal === 'dictation' && s.prefs.showDictations ? 'dictation' : 'all')
            }}
          />
        ) : (
          guide && (
            <AccessGuide
              s={s}
              initial={guide}
              close={() => showGuide(undefined)}
              onReturn={() => setChooseAgain(true)}
            />
          )
        )}
      </SetupFrame>
    )
  }
  return (
    <div
      onDragEnter={(event) => {
        if (!event.dataTransfer.types.includes('Files')) return
        event.preventDefault()
        if (liveId || !uploadKind) return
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
        const kind = uploadKind
        if (!files.length) return
        if (liveId) {
          void window.resona
            .attachFiles(liveId, files)
            .catch(() => toast(t('Не удалось прикрепить файл.', 'Could not attach the file.')))
          return
        }
        if (!kind) return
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
          {uploadKind === 'note'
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
              <FrameButtons quit={!s.prefs.quitToTray} />
            ) : (
              <div className="wordmark">
                <Mark testBuild={s.testBuild} />
                Resona
              </div>
            )}
            {!collapsed && !drawer && (
              <button
                className="sidebar-version"
                aria-label={t('Проверить обновления', 'Check for updates')}
                data-hint={'Resona ' + s.appVersion}
                onClick={() => setSupport('updates')}
              >
                {s.appVersion.replace('-beta.', ' β')}
              </button>
            )}
            <IconButton label={t('Скрыть панель', 'Hide sidebar')} onClick={toolbar}>
              <SidebarIcon />
            </IconButton>
          </div>
          <nav>
            {visibleSections(s.prefs).map((p) => {
              const Icon = sectionIcons[p]
              return (
                <button key={p} aria-pressed={p === section} onClick={() => go(p)}>
                  <Icon />
                  {titles[p]}
                  {p === 'objects' && <BetaBadge inline />}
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
        {(canRecord || liveId) && (
          <div className="aside-recorder">
            <RecorderBar s={s} access={() => settings('access')} />
          </div>
        )}
      </aside>
      <main>
        <div className="toolbar">
          {s.mac && <FrameButtons quit={!s.prefs.quitToTray} />}
          <IconButton
            label={t('Показать панель', 'Show sidebar')}
            className={s.active ? 'opener is-recording' : 'opener'}
            onClick={toolbar}
          >
            <SidebarIcon />
          </IconButton>
          {current ? (
            <button className="back" onClick={back} aria-keyshortcuts="Meta+[ Alt+ArrowLeft">
              <ArrowLeft />
              {titles[page]}
            </button>
          ) : (
            <h1 className="section-title">
              {titles[section]}
              {section === 'objects' && <BetaBadge />}
            </h1>
          )}
          <div className="toolbar-drag-region" aria-hidden="true" />
          {(canRecord || liveId) && (
            <IconButton
              label={t('Свернуть в панель', 'Collapse to bar')}
              onClick={(event) => {
                const { x, y, width, height } = event.currentTarget.getBoundingClientRect()
                void call({ op: 'mini', anchor: { x, y, width, height } })
              }}
            >
              <Minimize2 />
            </IconButton>
          )}
          {!s.mac && <FrameButtons quit={!s.prefs.quitToTray} />}
        </div>
        <div ref={scroll} className="scroll">
          <div key={current?.id || section} className={'content appear ' + (!dock ? 'no-dock' : '')}>
            {current?.kind === 'dictation' ? (
              <DictationDetail key={current.id} s={s} e={current} back={back} />
            ) : current ? (
              <Detail
                setupModel={() => settings('voice')}
                key={current.id}
                openSource={open}
                sourceTopicId={selected.sourceTopicId}
                initialSection={selected.section}
                e={current}
                s={s}
                at={selected.at}
                channel={selected.channel}
                navigation={detail}
                editNote={(request) => assistantHandle.current?.editNote(request)}
                review={selected.review}
                back={back}
              />
            ) : page === 'search' ? (
              <SearchResults query={searchQuery} s={s} follow={follow} />
            ) : page === 'dictation' ? (
              <>
                <DictationTools
                  s={s}
                  settings={settings}
                  setup={() => showGuide({ goal: 'dictation', step: 'mic' })}
                />
                <DictationList s={s} />
              </>
            ) : page === 'vocabulary' ? (
              <Vocabulary
                value={s.prefs.vocabulary}
                onChange={(vocabulary) => void call({ op: 'settings', prefs: { vocabulary } })}
              />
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
              <TasksView s={s} />
            ) : page === 'objects' ? (
              <ObjectsView
                s={s}
                restore={selected.objects}
                open={(id, at, channel, path, topicId) => open(id, at, false, channel, path, topicId)}
              />
            ) : (
              <>
                {inLibrary && (
                  <div className="recording-filters">
                    {!!filters.length && (
                      <Segments<'all' | 'meeting' | 'note' | 'summaries'>
                        label={t('Тип записи', 'Recording type')}
                        options={filters.map((id) => ({
                          id,
                          label: id === 'all' ? t('Все', 'All') : titles[id],
                        }))}
                        value={page}
                        onChange={go}
                      />
                    )}
                    {uploadKind && (
                      <button
                        className="import-file secondary"
                        aria-label={t('Импорт', 'Import')}
                        onClick={act({ op: 'import', kind: uploadKind })}
                        data-hint={t(
                          'Аудио и голосовые сообщения · WAV, MP3, WebM, OGG, Opus, FLAC…',
                          'Audio and voice messages · WAV, MP3, WebM, OGG, Opus, FLAC…',
                        )}
                      >
                        <Upload />
                        <span>{t('Импорт', 'Import')}</span>
                      </button>
                    )}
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
                  review={(entry) => open(entry.id, -1, true)}
                />
              </>
            )}
          </div>
        </div>
        {guide && <AccessGuide s={s} initial={guide} close={() => showGuide(undefined)} />}
        {!guide &&
          support &&
          (typeof support === 'string' ? (
            <Support page={support} mac={s.mac} testBuild={s.testBuild} open={setSupport} />
          ) : (
            <WhatsNew
              version={s.appVersion}
              notes={support.notes}
              close={() => setSupport(undefined)}
            />
          ))}
        <div id="object-action-slot" />
        {assistant}
        <footer className="status-bar">
          <div className="job-state">
            <ImportQueueBar s={s} setup={() => settings('voice')} />
            <ProcessingStatus s={s} />
          </div>
          <button className="sync-open" onClick={() => settings('storage')}>
            <SyncIndicator s={s} />
          </button>
          {s.prefs.repo && s.keys.token && (!s.prefs.encrypted || s.keys.passphrase) && (
            <IconButton
              label={t('Синхронизировать', 'Sync')}
              disabled={s.syncing}
              onClick={act({ op: 'sync' })}
            >
              <RefreshCw size={14} />
            </IconButton>
          )}
          <IconButton
            label={t('Помощь и обновления', 'Help and updates')}
            onClick={() => setSupport('help')}
          >
            <CircleHelp size={14} />
          </IconButton>
        </footer>
        {object && (
          <TopicEditor
            entry={object.entry}
            topic={object.topic}
            prefs={s.prefs}
            entries={s.entries}
            close={() => editObject(undefined)}
            save={async (topic, description, unlinkRelations) =>
              !!(await saveTopic(object, topic, description, unlinkRelations))
            }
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
  // The unlock screen needs the locale before the library is open.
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
  testBuild,
  children,
  onPick,
}: {
  mac: boolean
  testBuild: boolean
  children: ReactNode
  onPick?: (language: Snapshot['prefs']['uiLanguage']) => void
}) {
  return (
    <div className={'shell collapsed setup ' + (mac ? 'mac' : 'windows')}>
      <main>
        <div className="toolbar">
          {mac && <FrameButtons setup={!!onPick} />}
          <div className="wordmark">
            <Mark testBuild={testBuild} />
            Resona
          </div>
          <div className="toolbar-drag-region" aria-hidden="true" />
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
  finish: (skip: boolean, goal?: 'combined' | 'dictation') => void
}) {
  if ('phase' in s && s.resumeAccess) return <Access s={s} done={() => finish(false)} />
  return (
    <div className="welcome intro">
      <h1>{t('Как будете пользоваться Resona?', 'How will you use Resona?')}</h1>
      <div className="guide-choices welcome-choices">
        <button
          className="welcome-choice"
          onClick={() => {
            rememberGuide(
              { goal: 'dictation', step: 'mic', welcome: true },
              'originalLibrary' in s && s.originalLibrary,
            )
            finish(true, 'dictation')
          }}
        >
          <svg className="welcome-illustration" viewBox="0 0 160 120" fill="none" aria-hidden="true">
            <rect x="37" y="16" width="86" height="88" rx="12" fill="currentColor" opacity=".10" />
            <path
              d="M53 39h35M53 50h53M53 61h27"
              stroke="currentColor"
              opacity=".72"
              strokeWidth="3"
              strokeLinecap="round"
            />
            <rect
              x="88"
              y="58"
              width="18"
              height="28"
              rx="9"
              fill="var(--bg)"
              stroke="currentColor"
              strokeWidth="2.5"
            />
            <path
              d="M82 77v2a15 15 0 0 0 30 0v-2M97 94v10M89 104h16"
              stroke="currentColor"
              strokeWidth="2.5"
              strokeLinecap="round"
            />
          </svg>
          <strong>{t('Только диктовка', 'Dictation only')}</strong>
          <span>{t('Вводите текст голосом в любом приложении.', 'Speak to type in any app.')}</span>
        </button>
        <button
          className="welcome-choice"
          onClick={() => {
            rememberGuide(
              { goal: 'combined', step: 'mic', welcome: true },
              'originalLibrary' in s && s.originalLibrary,
            )
            finish(true, 'combined')
          }}
        >
          <svg className="welcome-illustration" viewBox="0 0 160 120" fill="none" aria-hidden="true">
            <rect x="25" y="22" width="110" height="73" rx="12" fill="currentColor" opacity=".10" />
            <rect x="35" y="32" width="90" height="53" rx="7" stroke="currentColor" strokeWidth="2.5" />
            <circle cx="64" cy="51" r="7" fill="currentColor" opacity=".72" />
            <path
              d="M51 73c0-15 26-15 26 0"
              stroke="currentColor"
              opacity=".72"
              strokeWidth="2.5"
              strokeLinecap="round"
            />
            <path
              d="M88 52v13M95 46v25M102 54v9M109 49v19M71 96h18M80 86v10"
              stroke="currentColor"
              strokeWidth="2.5"
              strokeLinecap="round"
            />
          </svg>
          <strong>{t('Диктовка и встречи', 'Dictation and meetings')}</strong>
          <span>
            {t(
              'Записывайте встречи и получайте расшифровки.',
              'Dictate text and record conversations.',
            )}
          </span>
        </button>
      </div>
      <div className="intro-links">
        <button
          className="quiet"
          onClick={() => {
            rememberGuide(undefined, 'originalLibrary' in s && s.originalLibrary)
            finish(true)
          }}
        >
          {t('Пропустить', 'Skip')}
        </button>
        {__RESONA_TEST_TOOLS__ && s.testBuild && (
          <button className="quiet" onClick={act({ op: 'switchWorkspace', preview: true })}>
            <LibraryBig size={16} />
            {t('Открыть библиотеку', 'Open library')}
          </button>
        )}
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
  const readyToOpen = boot?.phase === 'opening' && !boot.error
  useEffect(() => {
    if (!readyToOpen) return
    // Paint the explanation before macOS can put its Keychain dialog over this window.
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => void call({ op: 'unlock' }))
    })
    return () => cancelAnimationFrame(frame)
  }, [readyToOpen])
  if (!boot) return null
  if (!language) applyLanguage(boot.language)
  if (boot.phase !== 'opening') {
    const open = (skip: boolean, goal?: 'combined' | 'dictation') =>
      void call({ op: 'initialize', language: language ?? boot.language, skip, goal })
    return (
      <SetupFrame
        mac={boot.mac}
        testBuild={boot.testBuild}
        onPick={(value) => {
          applyLanguage(value)
          changeLanguage(value)
          if (boot.phase === 'setup' && boot.resumeAccess)
            void call({ op: 'setupAccess', language: value })
        }}
      >
        {boot.phase === 'locked' ? (
          <UnlockLibrary
            retry={() => open(false)}
            preview={boot.previewLibrary}
            legacy={boot.legacyPassword}
          />
        ) : (
          <Welcome s={boot} finish={open} />
        )}
      </SetupFrame>
    )
  }
  const { error } = boot
  if (!error && boot.libraryProtection === 'plain') return null
  return (
    <div className="opening" data-unlocking={readyToOpen}>
      <Mark testBuild={boot.testBuild} />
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
        {__RESONA_TEST_TOOLS__ && error && boot.previewLibrary && (
          <button className="secondary" onClick={act({ op: 'switchWorkspace', preview: false })}>
            {t('К тестовой библиотеке', 'Open test library')}
          </button>
        )}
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
    let previous: Pick<Snapshot, 'revision' | 'entries'> | undefined
    let loading = false
    let disposed = false
    let missedRevision = -1
    async function refresh() {
      if (loading || disposed) return
      loading = true
      const value = await call<Snapshot>({ op: 'snapshot' })
      loading = false
      if (disposed || !value) return
      if (value.revision < missedRevision) return void refresh()
      if (!previous || value.revision >= previous.revision) receive(value)
    }
    function receive(next: Snapshot | WindowState | EntryChanges) {
      if ('changed' in next) {
        const merged = mergeChanges(previous, next)
        if (!merged) {
          missedRevision = Math.max(missedRevision, next.revision)
          void refresh()
          return
        }
        next = merged
      }
      applyAppearance(next.prefs)
      applyLanguage(next.prefs.uiLanguage)
      if ('entries' in next) {
        previous = { revision: next.revision, entries: next.entries }
        if (!compact) pruneDrafts(next.entries)
        set(next)
      } else set((old) => (old ? { ...old, ...next } : old))
    }
    const cleanup = window.resona.onState(receive)
    const downloadOff = window.resona.onDownloads(({ downloads, downloadSpeeds }) =>
      set((old) => (old ? { ...old, downloads, downloadSpeeds } : old)),
    )
    const progressOff = window.resona.onProgress((progress) =>
      set((old) => (old ? { ...old, progress } : old)),
    )
    void refresh()
    function show(e: Event) {
      notify((e as CustomEvent).detail)
    }
    window.addEventListener('toast', show)
    return () => {
      disposed = true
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
        <SetupFrame mac={s.mac} testBuild={s.testBuild}>
          <Welcome
            s={s}
            finish={(skip, goal) =>
              void call({
                op: 'settings',
                prefs: {
                  ...onboardingFeatures(goal),
                  onboarded: true,
                  modelsReviewed: skip,
                },
              })
            }
          />
        </SetupFrame>
      ) : !s.prefs.modelsReviewed ? (
        <SetupFrame mac={s.mac} testBuild={s.testBuild}>
          <ModelSetup s={s} />
        </SetupFrame>
      ) : (
        <Library s={s} />
      )}
      {feedback && (
        <button
          role="status"
          className="toast"
          data-key-notice={(!message && s?.keyNotice) || undefined}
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
observeMenuBlur()
createRoot(document.getElementById('root')!).render(<App />)
