import { Select, Range, DateTime } from './controls'
import { createPortal } from 'react-dom'
import {
  memo,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
  type Ref,
} from 'react'
import {
  ArrowUpRight,
  CalendarClock,
  Check,
  CircleCheck,
  Folder,
  List,
  Monitor,
  Network,
  Shapes,
  X,
  Pause,
  Pencil,
  Play,
  Plus,
  RotateCcw,
  Search,
  Sparkles,
  Tag,
  Trash2,
  User,
  Mic,
  Quote,
} from 'lucide-react'
import {
  objectLabels,
  dictationText,
  type Channel,
  type Entry,
  type Segment,
  type Snapshot,
  type Topic,
  type TopicEvidence,
  type TopicType,
} from '../desktop/domain'
import { locale, t, translateMessage, uiLanguage } from '../desktop/i18n'
import {
  builtInTopicTypes,
  customTypeNames,
  maxCustomType,
  maxTopicDescription,
  maxTopicTitle,
  normalizeTopicText,
  objectIndex,
  topicKey,
  topicEnabled,
  topicTypeKey,
  type TopicGroup,
  type TopicOccurrence,
} from '../desktop/objects'
import {
  busy,
  call,
  CopyText,
  date,
  IconButton,
  KindIcon,
  singular,
  Modal,
  stamp,
  time,
  toast,
  useAudioPlayer,
  Wave,
} from './common'
import { TaskFields } from './task-fields'
import { ObjectRelations } from './object-relations'
import './objects.css'
import { saveTopic, removeTopic } from './topic-actions'
import './detail.css'

type Patch = Partial<Pick<Entry, 'title' | 'notes' | 'segments' | 'objects' | 'createdAt' | 'endedAt'>>
type Draft = { base: Patch; patch: Patch }
type Tab = 'transcript' | 'notes' | 'objects'
type AudioTrack = 'mix' | Channel
type PlayerHandle = { seek: (at: number) => void }

const drafts = new Map<string, Draft>()
export function pruneDrafts(entries: Entry[]) {
  if (!drafts.size) return
  const present = new Set(entries.map((e) => e.id))
  for (const id of drafts.keys()) if (!present.has(id)) drafts.delete(id)
}
let objectTarget: { id: string; at: number; channel?: Channel } | undefined
const topicIcons = {
  person: User,
  project: Folder,
  term: Tag,
  fact: Quote,
  task: CircleCheck,
  custom: Shapes,
}
function topicName(type: TopicType) {
  return {
    person: t('Человек', 'Person'),
    project: t('Проект', 'Project'),
    term: t('Термин', 'Term'),
    fact: t('Факт', 'Fact'),
    task: t('Задача', 'Task'),
    custom: t('Свой тип', 'Custom type'),
  }[type]
}
function trackName(track: AudioTrack) {
  return {
    mix: t('Все дорожки', 'All tracks'),
    mic: t('Микрофон', 'Microphone'),
    system: t('Звук системы', 'System audio'),
  }[track]
}

function differs(a: unknown, b: unknown) {
  return a !== b && JSON.stringify(a) !== JSON.stringify(b)
}

function channelName(channel: Channel, entry: Entry) {
  if (entry.source === 'Импорт' && channel === 'system') return t('Аудиофайл', 'Audio file')
  if (channel === 'mic')
    return entry.kind === 'meeting'
      ? t('Вы · микрофон', 'You · microphone')
      : t('Микрофон', 'Microphone')
  return t('Системный звук', 'System audio')
}

function speakerName(segment: Segment, entry: Entry) {
  return segment.speaker
    ? t('Участник ', 'Speaker ') + segment.speaker + ' · ' + channelName(segment.channel, entry)
    : channelName(segment.channel, entry)
}
function dateInput(ms: number) {
  const local = new Date(ms)
  return new Date(ms - local.getTimezoneOffset() * 60_000).toISOString().slice(0, 16)
}

function MetadataEditor({
  entry,
  field,
  close,
  save,
}: {
  entry: Entry
  field: 'title' | 'date'
  close: () => void
  save: (patch: Patch) => void
}) {
  const [title, setTitle] = useState(entry.title)
  const [start, setStart] = useState(dateInput(entry.createdAt))
  function submit(event: FormEvent) {
    event.preventDefault()
    const value = new Date(start).getTime()
    if (!title.trim() || !Number.isFinite(value)) return
    const patch: Patch = {}
    if (field === 'title' && title.trim() !== entry.title) patch.title = title.trim()
    if (field === 'date' && start !== dateInput(entry.createdAt)) {
      patch.createdAt = value
      if (typeof entry.endedAt === 'number') patch.endedAt = entry.endedAt + value - entry.createdAt
    }
    save(patch)
    close()
  }
  return (
    <Modal
      title={
        field === 'title' ? t('Название записи', 'Recording title') : t('Дата и время', 'Date and time')
      }
      close={close}
    >
      <form className="rd-form" onSubmit={submit}>
        {field === 'title' && (
          <input
            aria-label={t('Название', 'Title')}
            placeholder={t('Название', 'Title')}
            value={title}
            onChange={(event) => setTitle(event.target.value)}
            required
            autoFocus
          />
        )}
        {field === 'date' && (
          <DateTime
            aria-label={
              entry.kind === 'meeting'
                ? t('Начало встречи', 'Meeting start')
                : t('Дата и время', 'Date and time')
            }
            type="datetime-local"
            value={start}
            onChange={(event) => setStart(event.target.value)}
            required
            autoFocus
          />
        )}
        <div className="actions">
          <button type="button" className="secondary" onClick={close}>
            {t('Отмена', 'Cancel')}
          </button>
          <button className="primary">{t('Готово', 'Done')}</button>
        </div>
      </form>
    </Modal>
  )
}

const Player = memo(function Player({
  entry,
  initialAt,
  handle,
  language,
}: {
  entry: Entry
  initialAt: number
  language: ReturnType<typeof uiLanguage>
  handle: Ref<PlayerHandle>
}) {
  const start = Math.max(0, Math.min(entry.duration, initialAt))
  const queued = useRef<number | null>(start)
  const resume = useRef(false)
  const [track, setTrack] = useState<AudioTrack>('mix')
  const [position, setPosition] = useState(start)
  const [playing, setPlaying] = useState(false)
  const [rate, setRate] = useState(1)
  const [error, setError] = useState(false)
  const hasMic = entry.tracks.some((track) => track.channel === 'mic')
  const hasSystem = entry.tracks.some((track) => track.channel === 'system')
  const picked = (track === 'mic' && !hasMic) || (track === 'system' && !hasSystem) ? 'mix' : track
  const audio = useAudioPlayer(entry.id + '/' + picked)

  function seek(ms: number) {
    const target = Math.min(entry.duration, Math.max(0, ms))
    setPosition(target)
    const player = audio.current
    if (player && player.readyState >= 1) player.currentTime = target / 1000
    else queued.current = target
  }
  useImperativeHandle(handle, () => ({ seek }), [entry.duration])

  function ready() {
    const player = audio.current
    if (!player) return
    player.playbackRate = rate
    if (queued.current !== null) {
      player.currentTime = queued.current / 1000
      queued.current = null
    }
    if (resume.current) void player.play().catch(() => setError(true))
    resume.current = false
  }
  function selectTrack(next: AudioTrack) {
    if (next === picked) return
    queued.current = audio.current?.readyState ? audio.current.currentTime * 1000 : position
    resume.current = playing
    setError(false)
    setTrack(next)
  }
  function toggle() {
    const player = audio.current
    if (!player) return
    if (!player.paused) {
      player.pause()
      return
    }
    setError(false)
    void player.play().catch(() => setError(true))
  }
  function changeRate(next: number) {
    setRate(next)
    if (audio.current) audio.current.playbackRate = next
  }

  return (
    <div className="rd-player">
      <audio
        key={entry.id + '/' + picked}
        ref={audio}
        preload="metadata"
        src={'resona-audio://' + entry.id + '/' + picked}
        onLoadedMetadata={ready}
        onTimeUpdate={(event) => {
          if (queued.current === null) setPosition(event.currentTarget.currentTime * 1000)
        }}
        onPlaying={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onEnded={() => setPlaying(false)}
        onError={() => {
          setError(true)
          setPlaying(false)
        }}
      />
      <div className="rd-playline">
        <IconButton
          className="rd-play"
          label={playing ? t('Пауза', 'Pause') : t('Воспроизвести', 'Play')}
          onClick={toggle}
        >
          {playing ? <Pause size={17} fill="currentColor" /> : <Play size={17} fill="currentColor" />}
        </IconButton>
        <Range
          type="range"
          min={0}
          max={Math.max(1, entry.duration)}
          step={1}
          value={Math.min(position, entry.duration)}
          onChange={(event) => seek(Number(event.target.value))}
          aria-label={t('Позиция воспроизведения', 'Playback position')}
          aria-valuetext={time(position) + t(' из ', ' of ') + time(entry.duration)}
        />
        <span className="rd-clock">
          {time(position)} <span>/ {time(entry.duration)}</span>
        </span>
      </div>
      <div className="rd-player-options">
        {hasMic && hasSystem ? (
          <Select
            aria-label={t('Дорожка', 'Track')}
            value={picked}
            onChange={(event) => selectTrack(event.target.value as AudioTrack)}
          >
            {(['mix', 'mic', 'system'] as const).map((item) => (
              <option key={item} value={item}>
                {trackName(item)}
              </option>
            ))}
          </Select>
        ) : (
          <span className="rd-muted">
            {hasMic ? channelName('mic', entry) : channelName('system', entry)}
          </span>
        )}
        <Select
          aria-label={t('Скорость воспроизведения', 'Playback speed')}
          value={rate}
          onChange={(event) => changeRate(Number(event.target.value))}
        >
          {[0.75, 1, 1.25, 1.5, 2].map((value) => (
            <option key={value} value={value}>
              {value.toLocaleString(language)}×
            </option>
          ))}
        </Select>
      </div>
      {error && (
        <p className="rd-muted" role="status">
          {t(
            'Не удалось воспроизвести звук. Проверьте доступность дорожки.',
            'Could not play audio. Check that the track is available.',
          )}
        </p>
      )}
    </div>
  )
})

function segmentLabel(entry: Entry, segment: Segment) {
  const preview = segment.text.replace(/\s+/g, ' ')
  return (
    time(segment.start) +
    ' · ' +
    speakerName(segment, entry) +
    ' · ' +
    (preview.length > 78 ? preview.slice(0, 75) + '…' : preview)
  )
}
function segmentIndex(segments: Segment[], at: number, channel?: Channel) {
  const exact = segments.findIndex(
    (segment) => segment.start === at && (!channel || channel === segment.channel),
  )
  if (exact >= 0) return exact
  let match = -1
  let distance = Infinity
  for (const [index, segment] of segments.entries()) {
    if (channel && channel !== segment.channel) continue
    const delta = at >= segment.start && at <= segment.end ? 0 : Math.abs(segment.start - at)
    if (delta < distance) {
      match = index
      distance = delta
    }
  }
  return match
}

function topicLabel(topic: Topic) {
  return topic.customType || topicName(topic.type)
}

function hasTopicSegment(topic: Topic, entry: Entry) {
  return entry.segments.length > 0 && (Boolean(topic.channel) || topic.origin !== 'manual')
}

const newCustomType = 'custom-new'
const typeOptions = (customTypes: string[]) =>
  customTypes.map((name) => ({
    name,
    key: topicTypeKey({ type: 'custom', customType: name }),
  }))

export function TopicEditor({
  prefs,
  entry,
  topic,
  row,
  initialType,
  initialSchedule,
  entries,
  close,
  save,
}: {
  prefs: Snapshot['prefs']
  entry?: Entry
  topic?: Topic
  row?: number
  initialType?: TopicType
  initialSchedule?: number
  entries: Entry[]
  close: () => void
  save: (topic: Topic) => boolean | Promise<boolean>
}) {
  const sources = entry?.objectRecord ? undefined : entry
  const [type, setType] = useState(topic ? topicTypeKey(topic) : (initialType ?? 'term'))
  const [customType, setCustomType] = useState('')
  const [title, setTitle] = useState(topic?.title ?? '')
  const titleField = useRef<HTMLTextAreaElement>(null)
  useEffect(() => {
    if (!titleField.current) return
    titleField.current.style.height = 'auto'
    titleField.current.style.height = Math.min(160, titleField.current.scrollHeight) + 'px'
  }, [title])
  const [description, setDescription] = useState(topic?.description ?? '')
  const [done, setDone] = useState(topic?.done ?? false)
  const [taskValid, setTaskValid] = useState(true)
  const [taskFields, setTaskFields] = useState<
    Pick<Topic, 'scheduledAt' | 'durationMinutes' | 'priority' | 'assignee' | 'tags'>
  >({
    scheduledAt: topic?.scheduledAt ?? initialSchedule,
    durationMinutes: topic?.durationMinutes,
    priority: topic?.priority,
    assignee: topic?.assignee,
    tags: topic?.tags,
  })
  const [related, setRelated] = useState(topic?.related ?? [])
  const [created, setCreated] = useState<Topic[]>([])
  const persisted = useRef(new Set<string>())
  const [saving, setSaving] = useState(false)
  const names = customTypeNames(entries)
  if (topic?.customType && !names.includes(topic.customType)) names.push(topic.customType)
  const labels = typeOptions(names)
  const index = useMemo(
    () => objectIndex(entries, prefs),
    [entries, prefs.showObjects, prefs.showTasks],
  )
  const catalog = [...index.groups.values()].filter((group) => group.key !== (topic && topicKey(topic)))
  // Use the canonical occurrence ID for the combobox, retaining unknown or hidden links.
  const linked = related.map((id) => index.groups.get(index.byId.get(id) ?? '')?.primary.topic.id ?? id)
  const choices = [
    ...new Map(
      [...catalog.map((group) => group.primary.topic), ...created].map((object) => [object.id, object]),
    ).values(),
  ].sort((a, b) => a.title.localeCompare(b.title, locale()))
  const canSave =
    (type !== 'task' || taskValid) && !!title.trim() && (type !== newCustomType || !!customType.trim())
  const sourceIndex =
    row ??
    (topic && sources && hasTopicSegment(topic, sources)
      ? segmentIndex(sources.segments, topic.at, topic.channel)
      : !topic && sources?.segments.length
        ? 0
        : -1)
  const sourceSegment = sources?.segments[sourceIndex]

  async function submit(event: FormEvent) {
    event.preventDefault()
    if (!canSave || saving) return
    const customName =
      type === newCustomType ? customType.trim() : labels.find((label) => label.key === type)?.name
    const name = customName
      ? (names.find((name) => normalizeTopicText(name) === normalizeTopicText(customName)) ??
        customName)
      : undefined
    const next: Topic = {
      id: topic?.id ?? crypto.randomUUID(),
      title: title.trim(),
      type: name ? 'custom' : (type as TopicType),
      customType: name,
      description: description.trim() || undefined,
      at: topic?.at ?? sourceSegment?.start ?? 0,
      channel: topic?.channel ?? sourceSegment?.channel,
      done: type === 'task' ? done : undefined,
      ...(type === 'task' ? taskFields : {}),
      related: related.length ? [...new Set(related)] : undefined,
      origin: 'manual',
      evidence: topic?.evidence,
    }
    setSaving(true)
    try {
      for (const object of created.filter((object) => related.includes(object.id))) {
        if (persisted.current.has(object.id)) continue
        if (!(await saveTopic(undefined, object))) return
        persisted.current.add(object.id)
      }
      if (await save(next)) close()
    } finally {
      setSaving(false)
    }
  }
  return (
    <Modal
      title={
        type === 'task'
          ? topic
            ? t('Изменить задачу', 'Edit task')
            : t('Новая задача', 'New task')
          : topic
            ? t('Редактировать объект', 'Edit object')
            : t('Добавить объект', 'Add object')
      }
      close={() => {
        if (!saving) close()
      }}
    >
      <form className="rd-form rd-topic-form object-editor" onSubmit={(event) => void submit(event)}>
        <fieldset disabled={saving} className="object-editor-fields">
          <div className="object-editor-heading">
            {type === 'task' && (
              <label className="object-task-check">
                <input
                  type="checkbox"
                  checked={done}
                  onChange={(event) => setDone(event.target.checked)}
                  aria-label={t('Выполнено', 'Done')}
                />
                <span aria-hidden>{done && <Check size={14} />}</span>
              </label>
            )}
            <textarea
              ref={titleField}
              rows={1}
              aria-label={t('Название', 'Title')}
              data-initial-field
              placeholder={
                type === 'task'
                  ? t('Название задачи', 'Task title')
                  : t('Название объекта', 'Object title')
              }
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              maxLength={Math.max(maxTopicTitle, topic?.title.length ?? 0)}
              required
              autoFocus
            />
          </div>
          {initialType !== 'task' && (
            <Select
              aria-label={t('Тип объекта', 'Object type')}
              value={type}
              onChange={(event) => setType(event.target.value)}
            >
              {builtInTopicTypes
                .filter(
                  (value) =>
                    (value !== 'task' || prefs.showTasks) &&
                    (value !== 'fact' || topic?.type === 'fact'),
                )
                .map((value) => (
                  <option key={value} value={value}>
                    {topicName(value)}
                  </option>
                ))}
              {labels.map(({ name, key }) => (
                <option key={key} value={key}>
                  {name}
                </option>
              ))}
              <option value={newCustomType}>{t('Новый тип…', 'New type…')}</option>
            </Select>
          )}
          {type === newCustomType && (
            <label className="object-custom-type">
              <span>{t('Название типа', 'Type name')}</span>
              <input
                aria-label={t('Название типа', 'Type name')}
                placeholder={t('Например, Компания', 'For example, Company')}
                value={customType}
                maxLength={maxCustomType}
                onChange={(event) => setCustomType(event.target.value)}
                required
              />
              <small>
                {t(
                  'Одинаковые названия объединяются без учёта регистра.',
                  'Names are matched regardless of case.',
                )}
              </small>
            </label>
          )}
          <textarea
            aria-label={t('Описание', 'Description')}
            placeholder={t('Описание', 'Description')}
            value={description}
            rows={3}
            maxLength={maxTopicDescription}
            onChange={(event) => setDescription(event.target.value)}
          />
          {type === 'task' && (
            <TaskFields value={taskFields} onChange={setTaskFields} onValidityChange={setTaskValid} />
          )}
          {prefs.showObjects && (
            <ObjectRelations
              objects={choices}
              value={[...new Set(linked)]}
              customTypes={names}
              disabled={saving}
              onChange={setRelated}
              onCreate={(title, type, customType) => {
                const object: Topic = {
                  id: crypto.randomUUID(),
                  type,
                  customType,
                  title,
                  at: 0,
                  origin: 'manual',
                }
                setCreated((current) => [...current, object])
                setRelated((current) => [...current, object.id])
              }}
            />
          )}
          {sources && (
            <section className="object-source-preview" aria-label={t('Источник', 'Source')}>
              <small>{t('Источник', 'Source')}</small>
              <strong>{sources.title}</strong>
              {sourceSegment && <p>{sourceSegment.text}</p>}
            </section>
          )}
        </fieldset>
        <div className="actions">
          <button type="button" className="secondary" disabled={saving} onClick={close}>
            {t('Отмена', 'Cancel')}
          </button>
          <button className="primary" disabled={!canSave || saving}>
            {saving
              ? t('Сохранение…', 'Saving…')
              : topic
                ? t('Сохранить', 'Save')
                : t('Добавить', 'Add')}
          </button>
        </div>
      </form>
    </Modal>
  )
}

function SegmentEditor({
  segment,
  close,
  save,
}: {
  segment: Segment
  close: () => void
  save: (text: string) => void
}) {
  const [text, setText] = useState(segment.text)
  return (
    <Modal title={t('Реплика · ', 'Segment · ') + time(segment.start)} close={close}>
      <form
        className="rd-form"
        onSubmit={(event) => {
          event.preventDefault()
          if (text.trim()) {
            save(text.trim())
            close()
          }
        }}
      >
        <label>
          <textarea
            aria-label={t('Текст', 'Text')}
            placeholder={t('Текст реплики', 'Segment text')}
            value={text}
            onChange={(event) => setText(event.target.value)}
            autoFocus
            rows={6}
            required
          />
        </label>
        <div className="actions">
          <button type="button" className="secondary" onClick={close}>
            {t('Отмена', 'Cancel')}
          </button>
          <button className="primary" disabled={!text.trim()}>
            {t('Готово', 'Done')}
          </button>
        </div>
      </form>
    </Modal>
  )
}

function DictationEditor({
  segments,
  close,
  save,
}: {
  segments: Segment[]
  close: () => void
  save: (segments: Segment[]) => void
}) {
  const original = dictationText(segments)
  const [text, setText] = useState(original)
  return (
    <Modal title={t('Текст диктовки', 'Dictation text')} close={close}>
      <form
        className="rd-form"
        onSubmit={(event) => {
          event.preventDefault()
          const words = text.trim().split(/\s+/)
          if (!text.trim()) return
          if (words.join(' ') !== original) {
            let offset = 0
            save(
              segments.map((segment, index) => {
                const count =
                  index === segments.length - 1
                    ? words.length - offset
                    : (segment.text.trim().match(/\S+/g)?.length ?? 0)
                const updated = words.slice(offset, offset + count).join(' ')
                offset += count
                return { ...segment, text: updated }
              }),
            )
          }
          close()
        }}
      >
        <label>
          <textarea
            aria-label={t('Текст', 'Text')}
            value={text}
            onChange={(event) => setText(event.target.value)}
            autoFocus
            rows={6}
            required
          />
        </label>
        <div className="actions">
          <button type="button" className="secondary" onClick={close}>
            {t('Отмена', 'Cancel')}
          </button>
          <button className="primary" disabled={!text.trim()}>
            {t('Готово', 'Done')}
          </button>
        </div>
      </form>
    </Modal>
  )
}

function Rewrite({
  id,
  notes,
  close,
  apply,
}: {
  id: string
  notes: string
  close: () => void
  apply: (text: string) => void
}) {
  const [instruction, setInstruction] = useState('')
  const [candidate, setCandidate] = useState('')
  const [working, setWorking] = useState(false)
  async function submit(event: FormEvent) {
    event.preventDefault()
    if (!instruction.trim() || working) return
    setWorking(true)
    const result = await call<string>({ op: 'rewrite', id, notes, instruction: instruction.trim() })
    setWorking(false)
    if (result) setCandidate(result)
  }
  return (
    <Modal title={t('Правка заметки с ИИ', 'Edit note with AI')} close={close}>
      <form className="rd-form" onSubmit={submit}>
        <label>
          <textarea
            aria-label={t('Что изменить?', 'What should change?')}
            autoFocus
            value={instruction}
            rows={2}
            placeholder={t(
              'Например, выдели решения и следующие шаги',
              'For example, highlight decisions and next steps',
            )}
            onChange={(event) => {
              setInstruction(event.target.value)
              setCandidate('')
            }}
            disabled={working}
          />
        </label>
        {candidate && (
          <div className="rd-preview">
            {notes && (
              <section>
                <h3>{t('Текущий текст', 'Current text')}</h3>
                <div>{notes}</div>
              </section>
            )}
            <section>
              <h3>{t('Предложение ИИ', 'AI suggestion')}</h3>
              <div>{candidate}</div>
            </section>
          </div>
        )}
        <div className="actions">
          <button type="button" className="secondary" onClick={close}>
            {t('Отмена', 'Cancel')}
          </button>
          {candidate ? (
            <button
              type="button"
              className="primary"
              onClick={() => {
                apply(candidate)
                close()
              }}
            >
              {t('Применить к черновику', 'Apply to draft')}
            </button>
          ) : (
            <button className="primary" disabled={!instruction.trim() || working}>
              {working ? t('Готовим правку…', 'Preparing edit…') : t('Предпросмотр', 'Preview')}
            </button>
          )}
        </div>
      </form>
    </Modal>
  )
}

type Dialog =
  | { kind: 'title' | 'date' | 'rewrite' | 'transcribe' | 'delete' }
  | { kind: 'dictation' }
  | { kind: 'segment'; row: number }
  | { kind: 'topic'; topic?: Topic; row?: number }

export function Detail({
  s,
  e,
  back,
  at,
  dock,
}: {
  s: Snapshot
  e: Entry
  back: () => void
  at: number
  dock?: ReactNode
}) {
  const [dockHost, setDockHost] = useState<HTMLElement | null>(null)
  useEffect(() => setDockHost(document.getElementById('detail-dock')), [])
  const notesFirst = e.kind !== 'dictation' && (s.prefs.autoIndex || !!e.analysisSummary)
  const [draft, setDraft] = useState(() => drafts.get(e.id))
  const [saved, setSaved] = useState<Entry>()
  const [saving, setSaving] = useState(false)
  const [dialog, setDialog] = useState<Dialog | null>(null)
  const [tab, setTab] = useState<Tab>(() => {
    if (at >= 0 && e.segments.length) return 'transcript'
    return notesFirst || (!e.segments.length && !!e.notes) || (e.kind === 'note' && !e.tracks.length)
      ? 'notes'
      : 'transcript'
  })
  const [selected, setSelected] = useState(-1)
  const player = useRef<PlayerHandle>(null)
  const target = useRef<HTMLDivElement>(null)
  const followedAt = useRef<number | undefined>(undefined)
  const base = saved && saved.updatedAt > e.updatedAt ? saved : e
  const entry = draft ? { ...base, ...draft.patch } : base
  const { showObjects, showTasks } = s.prefs
  const topics = entry.objects.filter((topic) => topicEnabled(s.prefs, topic))
  const hasAudio = s.media.includes(e.id) && e.duration > 0
  const analyzing = s.analyzing.includes(e.id)
  const locked = busy(e) || analyzing
  const conflicting =
    draft &&
    (Object.keys(draft.patch) as (keyof Patch)[]).some((field) =>
      differs(draft.base[field], base[field]),
    )
  const close = () => setDialog(null)

  useEffect(() => {
    if (at < 0 || !entry.segments.length || followedAt.current === at) return
    followedAt.current = at
    const channel =
      objectTarget?.id === e.id && objectTarget.at === at ? objectTarget.channel : undefined
    setTab('transcript')
    setSelected(segmentIndex(entry.segments, at, channel))
    player.current?.seek(at)
  }, [at, e.id, entry.segments])
  useEffect(() => {
    if (tab === 'transcript' && selected >= 0) target.current?.scrollIntoView({ block: 'nearest' })
  }, [tab, selected])

  function keep(next: Draft | undefined) {
    if (next) drafts.set(e.id, next)
    else drafts.delete(e.id)
    setDraft(next)
  }
  useEffect(() => {
    if (!draft || drafts.get(e.id) === draft) return
    const latest = drafts.get(e.id)
    if (
      !latest &&
      Object.keys(draft.patch).every(
        (field) => !differs(base[field], draft.patch[field as keyof Patch]),
      )
    )
      setDraft(undefined)
  }, [base, draft, e.id])

  function stage(patch: Patch) {
    // Keep only the edited fields, not every track and transcript of a renamed meeting.
    const original = { ...draft?.base }
    const changes = { ...draft?.patch, ...patch }
    for (const field of Object.keys(patch) as (keyof Patch)[]) {
      if (!Object.hasOwn(original, field)) Object.assign(original, { [field]: base[field] })
      if (!differs(original[field], changes[field])) {
        delete changes[field]
        delete original[field]
      }
    }
    keep(Object.keys(changes).length ? { base: original, patch: changes } : undefined)
  }
  async function save() {
    if (!draft || saving) return
    setSaving(true)
    const updated = await call<Entry>({
      op: 'save',
      id: e.id,
      revision: base.updatedAt,
      patch: draft.patch,
    })
    setSaving(false)
    if (!updated) return
    setSaved(updated)
    if (drafts.get(e.id) === draft) keep(undefined)
  }
  async function analyze() {
    try {
      await window.resona.invoke({ op: 'index', id: e.id })
      setTab((current) => (current === 'transcript' ? 'notes' : current))
    } catch (error) {
      toast(translateMessage(error instanceof Error ? error.message : String(error)))
    }
  }
  async function remove() {
    try {
      await window.resona.invoke({ op: 'delete', id: e.id })
      drafts.delete(e.id)
      back()
    } catch (error) {
      toast(translateMessage(error instanceof Error ? error.message : String(error)))
    }
  }
  function jump(at: number, channel?: Channel) {
    player.current?.seek(at)
    const row = segmentIndex(entry.segments, at, channel)
    if (row >= 0) {
      setSelected(row)
      setTab('transcript')
    }
  }
  function putTopic(topic: Topic) {
    const exists = entry.objects.some((item) => item.id === topic.id)
    stage({
      objects: exists
        ? entry.objects.map((item) => (item.id === topic.id ? topic : item))
        : [...entry.objects, topic],
    })
  }

  return (
    <article className="rd-page">
      <header className="rd-heading">
        <div className="rd-kicker">
          <KindIcon kind={e.kind} />
          <button
            type="button"
            className="rd-date"
            disabled={saving}
            onClick={() => setDialog({ kind: 'date' })}
            data-hint={t('Изменить дату и время', 'Edit date and time')}
          >
            <CalendarClock size={14} />
            <span>
              {date(entry.createdAt)} · {stamp(entry.createdAt)}
              {typeof entry.endedAt === 'number' ? ' – ' + stamp(entry.endedAt) : ''}
            </span>
          </button>
        </div>
        <div className="rd-title">
          <h1>
            <button
              type="button"
              className="rd-title-edit"
              disabled={saving}
              onClick={() => setDialog({ kind: 'title' })}
              data-hint={t('Изменить название', 'Edit title')}
            >
              {entry.title}
            </button>
          </h1>
        </div>
      </header>

      {hasAudio && <Player entry={e} initialAt={at} handle={player} language={uiLanguage()} />}
      {!hasAudio && e.tracks.length > 0 && (
        <p className="rd-muted" role="status">
          {t('Аудио недоступно на этом устройстве.', 'Audio is unavailable on this device.')}
        </p>
      )}
      {e.message && (
        <p className="rd-notice" role="status">
          {translateMessage(e.message)}
        </p>
      )}
      {draft && (
        <div className="rd-draft" role="group" aria-label={t('Черновик', 'Draft')}>
          <span role="status">
            {conflicting
              ? t(
                  'У записи появилась новая версия. Черновик сохранён в этом окне.',
                  'This recording has a newer version. Your draft is still in this window.',
                )
              : t('Есть несохранённые изменения', 'Unsaved changes')}
          </span>
          <div className="rd-inline">
            <button className="secondary" disabled={saving} onClick={() => keep(undefined)}>
              {t('Сбросить', 'Discard')}
            </button>
            <button className="primary" disabled={saving || locked} onClick={() => void save()}>
              {saving
                ? t('Сохраняем…', 'Saving…')
                : conflicting
                  ? t('Сохранить мою версию', 'Save my version')
                  : t('Сохранить', 'Save')}
            </button>
          </div>
        </div>
      )}

      <div className="rd-workbench">
        <nav className="rd-tabs" aria-label={t('Разделы записи', 'Recording sections')}>
          {(
            [
              ...(notesFirst
                ? ([
                    ['notes', t('Заметка', 'Note')],
                    ['transcript', t('Расшифровка', 'Transcript')],
                  ] as const)
                : ([
                    ['transcript', t('Расшифровка', 'Transcript')],
                    ['notes', t('Заметка', 'Note')],
                  ] as const)),
              ['objects', showObjects ? t('Объекты', 'Objects') : t('Задачи', 'Tasks')],
            ] as const
          )
            .filter(([id]) => id !== 'objects' || showObjects || showTasks)
            .map(([id, label]) => (
              <button key={id} type="button" aria-pressed={tab === id} onClick={() => setTab(id)}>
                {label}
              </button>
            ))}
        </nav>
        <div className="rd-tools">
          {tab === 'transcript' && entry.segments.length > 0 && (
            <CopyText
              text={
                entry.kind === 'dictation'
                  ? dictationText(entry.segments)
                  : entry.segments.map((segment) => segment.text).join('\n')
              }
            />
          )}
          {tab === 'notes' && entry.notes && <CopyText text={entry.notes} />}
          {tab === 'objects' && (
            <IconButton
              label={
                showObjects ? t('Добавить объект', 'Add object') : t('Добавить задачу', 'Add task')
              }
              disabled={saving}
              onClick={() => setDialog({ kind: 'topic' })}
            >
              <Plus size={17} />
            </IconButton>
          )}
          <IconButton
            label={t('Удалить запись', 'Delete recording')}
            disabled={locked || saving}
            onClick={() => setDialog({ kind: 'delete' })}
          >
            <Trash2 size={16} />
          </IconButton>
        </div>
      </div>

      {tab === 'transcript' && (
        <section aria-label={t('Расшифровка', 'Transcript')}>
          {entry.segments.length && entry.kind === 'dictation' ? (
            <div
              className="rd-segment"
              style={{ gridTemplateColumns: 'minmax(0, 1fr) auto' }}
              ref={target}
            >
              <div className="rd-reply">
                <p>{dictationText(entry.segments)}</p>
              </div>
              <div className="rd-row-tools">
                <IconButton
                  label={t('Редактировать текст', 'Edit text')}
                  disabled={saving}
                  onClick={() => setDialog({ kind: 'dictation' })}
                >
                  <Pencil size={14} />
                </IconButton>
              </div>
            </div>
          ) : entry.segments.length ? (
            <div className="rd-segments">
              {entry.segments.map((segment, row) => {
                const LabelIcon = segment.channel === 'mic' ? Mic : Monitor
                return (
                  <div
                    key={row}
                    ref={row === selected ? target : undefined}
                    className="rd-segment"
                    data-selected={row === selected}
                  >
                    <button
                      className="rd-timestamp"
                      type="button"
                      onClick={() => jump(segment.start, segment.channel)}
                      aria-label={t('К реплике на ', 'Go to segment at ') + time(segment.start)}
                    >
                      {time(segment.start)}
                    </button>
                    <div className="rd-reply">
                      <span
                        className="rd-channel"
                        data-source={segment.channel}
                        data-speaker={segment.speaker}
                      >
                        <LabelIcon size={13} />
                        {speakerName(segment, entry)}
                      </span>
                      <p>{segment.text}</p>
                    </div>
                    <div className="rd-row-tools">
                      <IconButton
                        label={t('Редактировать реплику', 'Edit segment')}
                        disabled={saving}
                        onClick={() => setDialog({ kind: 'segment', row })}
                      >
                        <Pencil size={14} />
                      </IconButton>
                      {(showObjects || showTasks) && (
                        <IconButton
                          label={
                            showObjects
                              ? t('Связать объект с репликой', 'Link object to segment')
                              : t('Создать задачу из реплики', 'Create task from segment')
                          }
                          disabled={saving}
                          onClick={() => setDialog({ kind: 'topic', row })}
                        >
                          <Plus size={16} />
                        </IconButton>
                      )}
                    </div>
                  </div>
                )
              })}
            </div>
          ) : (
            <p className="rd-empty">
              {busy(e)
                ? t(
                    'Расшифровка появится после обработки.',
                    'The transcript will appear after processing.',
                  )
                : t('Расшифровки пока нет.', 'No transcript yet.')}
            </p>
          )}
        </section>
      )}

      {tab === 'notes' && (
        <section className="rd-notes" aria-label={t('Заметка', 'Note')}>
          <textarea
            aria-label={t('Текст заметки', 'Note text')}
            disabled={saving}
            value={entry.notes}
            placeholder={t('Напишите заметку…', 'Write a note…')}
            onChange={(event) => stage({ notes: event.target.value })}
          />
          <div className="rd-commands">
            <button
              className="secondary"
              disabled={
                saving || !!draft?.patch.segments || (!entry.notes.trim() && !entry.segments.length)
              }
              data-hint={
                draft?.patch.segments
                  ? t('Сначала сохраните изменения расшифровки', 'Save transcript changes first')
                  : undefined
              }
              onClick={() => setDialog({ kind: 'rewrite' })}
            >
              <Sparkles size={14} />
              {t('Правка с ИИ', 'Edit with AI')}
            </button>
          </div>
        </section>
      )}

      {tab === 'objects' && (
        <section
          aria-label={
            showObjects
              ? t('Объекты записи', 'Recording objects')
              : t('Задачи записи', 'Recording tasks')
          }
        >
          {topics.length ? (
            <ul className="rd-topics">
              {topics.map((topic) => {
                const Icon = topicIcons[topic.type]
                const row = hasTopicSegment(topic, entry)
                  ? segmentIndex(entry.segments, topic.at, topic.channel)
                  : -1
                return (
                  <li key={topic.id} data-done={Boolean(topic.done)}>
                    <div className="rd-topic-symbol" data-type={topic.type}>
                      <Icon size={17} />
                    </div>
                    <div className="rd-topic-text">
                      <strong>{topic.title}</strong>
                      <span>
                        {topicLabel(topic)}
                        {topic.done && t(' · Выполнено', ' · Done')}
                      </span>
                    </div>
                    <div className="rd-topic-actions">
                      {row >= 0 && entry.kind !== 'dictation' && (
                        <button
                          className="rd-timestamp"
                          onClick={() => jump(topic.at, topic.channel)}
                          data-hint={segmentLabel(entry, entry.segments[row])}
                        >
                          {time(topic.at)}
                        </button>
                      )}
                      {topic.type === 'task' && (
                        <IconButton
                          label={
                            topic.done
                              ? t('Вернуть в работу', 'Reopen task')
                              : t('Отметить выполненной', 'Mark as done')
                          }
                          aria-pressed={!!topic.done}
                          disabled={saving}
                          onClick={() => putTopic({ ...topic, done: !topic.done })}
                        >
                          <Check size={16} />
                        </IconButton>
                      )}
                      <IconButton
                        label={
                          topic.type === 'task'
                            ? t('Изменить задачу', 'Edit task')
                            : t('Редактировать объект', 'Edit object')
                        }
                        disabled={saving}
                        onClick={() => setDialog({ kind: 'topic', topic })}
                      >
                        <Pencil size={14} />
                      </IconButton>
                      <IconButton
                        label={
                          topic.type === 'task'
                            ? t('Удалить задачу', 'Delete task')
                            : t('Удалить объект', 'Delete object')
                        }
                        disabled={saving}
                        onClick={() =>
                          stage({ objects: entry.objects.filter((item) => item.id !== topic.id) })
                        }
                      >
                        <Trash2 size={14} />
                      </IconButton>
                    </div>
                  </li>
                )
              })}
            </ul>
          ) : (
            <p className="rd-empty">
              {!showObjects
                ? t(
                    'Добавьте задачу вручную или запустите анализ записи с ИИ.',
                    'Add a task or analyze the recording with AI.',
                  )
                : t(
                    'Добавьте объект вручную или запустите анализ записи с ИИ.',
                    'Add an object or run AI analysis.',
                  )}
            </p>
          )}
        </section>
      )}

      {(dialog?.kind === 'title' || dialog?.kind === 'date') && (
        <MetadataEditor entry={entry} field={dialog.kind} close={close} save={stage} />
      )}
      {dialog?.kind === 'dictation' && (
        <DictationEditor
          segments={entry.segments}
          close={close}
          save={(segments) => stage({ segments })}
        />
      )}
      {dialog?.kind === 'segment' && entry.segments[dialog.row] && (
        <SegmentEditor
          segment={entry.segments[dialog.row]}
          close={close}
          save={(text) =>
            stage({
              segments: entry.segments.map((segment, row) =>
                row === dialog.row ? { ...segment, text } : segment,
              ),
            })
          }
        />
      )}
      {dialog?.kind === 'topic' && (
        <TopicEditor
          prefs={s.prefs}
          initialType={!showObjects ? 'task' : undefined}
          entry={entry}
          topic={dialog.topic}
          row={dialog.row}
          close={close}
          entries={s.entries.map((record) => (record.id === entry.id ? entry : record))}
          save={(topic) => {
            putTopic(topic)
            return true
          }}
        />
      )}
      {dialog?.kind === 'rewrite' && (
        <Rewrite id={e.id} notes={entry.notes} close={close} apply={(notes) => stage({ notes })} />
      )}
      {dialog?.kind === 'transcribe' && (
        <Modal title={t('Расшифровать снова?', 'Transcribe again?')} close={close}>
          <div className="rd-form">
            <p>
              {t(
                'Если обработка завершится успешно, новая расшифровка заменит текущий текст.',
                'The new transcript will replace the current text once processing finishes.',
              )}
            </p>
            <div className="actions">
              <button className="secondary" onClick={close}>
                {t('Отмена', 'Cancel')}
              </button>
              <button
                className="primary"
                onClick={() => {
                  close()
                  void call({ op: 'transcribe', id: e.id })
                }}
              >
                {t('Расшифровать', 'Transcribe')}
              </button>
            </div>
          </div>
        </Modal>
      )}
      {dialog?.kind === 'delete' && (
        <Modal title={t('Удалить запись?', 'Delete recording?')} close={close}>
          <div className="rd-form">
            <p>
              {t(
                `«${entry.title}» будет удалена вместе с аудио, заметкой и объектами.`,
                `“${entry.title}” and its audio, note, and objects will be deleted.`,
              )}
            </p>
            <div className="actions">
              <button className="secondary" onClick={close}>
                {t('Отмена', 'Cancel')}
              </button>
              <button className="primary" onClick={() => void remove()}>
                {t('Удалить', 'Delete')}
              </button>
            </div>
          </div>
        </Modal>
      )}
      {dockHost &&
        createPortal(
          <div className="rd-dock">
            {' '}
            <div className="rd-dock-actions">
              {(hasAudio || busy(e)) && (
                <button
                  className="secondary"
                  disabled={locked || saving || !!draft}
                  onClick={() => {
                    if (entry.segments.length) setDialog({ kind: 'transcribe' })
                    else void call({ op: 'transcribe', id: e.id })
                  }}
                >
                  <RotateCcw size={14} />
                  {busy(e)
                    ? t('Обработка…', 'Processing…')
                    : entry.segments.length
                      ? t('Расшифровать снова', 'Transcribe again')
                      : t('Расшифровать', 'Transcribe')}
                </button>
              )}
              {!!entry.segments.length && (
                <button
                  className="secondary"
                  disabled={locked || saving || !!draft}
                  onClick={() => void analyze()}
                >
                  <Sparkles size={14} />
                  {analyzing ? t('Анализируем…', 'Analyzing…') : t('Анализ с ИИ', 'Analyze with AI')}
                </button>
              )}
            </div>
            {dock}
          </div>,
          dockHost,
        )}
    </article>
  )
}

function mentionCount(count: number) {
  const form = new Intl.PluralRules(locale()).select(count)
  const noun =
    form === 'one'
      ? t('источник', 'source')
      : form === 'few'
        ? t('источника', 'sources')
        : t('источников', 'sources')
  return `${count} ${noun}`
}

function topicSources(group: TopicGroup) {
  return group.occurrences.filter(({ entry }) => !entry.objectRecord)
}

function ObjectSymbol({ topic }: { topic: Topic }) {
  const Icon = topicIcons[topic.type]
  return (
    <span className="rd-topic-symbol" data-type={topic.type}>
      <Icon aria-hidden="true" size={16} />
    </span>
  )
}

type GraphNode = {
  key: string
  label: string
  caption: string
  icon: typeof Shapes
  type: string
  activate: () => void
  links: Set<string>
}

function ObjectGraph({
  group,
  linked,
  all,
  select,
  jump,
  inspect,
}: {
  group: TopicGroup
  linked: TopicGroup[]
  all: Map<string, TopicGroup>
  select: (key: string) => void
  jump: (occurrence: TopicOccurrence) => void
  inspect: () => void
}) {
  const [offset, setOffset] = useState(0)
  const [hover, setHover] = useState('')
  const sources = [...new Map(topicSources(group).map((source) => [source.entry.id, source])).values()]
  // Six slots keep labels readable without a physics loop or a constantly running canvas.
  const pageSize = 6
  const pages = Math.ceil(linked.length / pageSize)
  const page = Math.min(offset, Math.max(0, pages - 1))
  const start = page * pageSize
  const describe = (node: TopicGroup): GraphNode => {
    const { topic } = node.primary
    return {
      key: node.key,
      label: topic.title,
      caption: topicLabel(topic),
      icon: topicIcons[topic.type],
      type: topic.type,
      activate: node === group ? inspect : () => select(node.key),
      links: node.links,
    }
  }
  const adjacent = linked.slice(start, start + pageSize)
  const nodes = [describe(group), ...adjacent.map(describe)]
  if (pages === 1) {
    const visible = new Set(nodes.map((n) => n.key))
    outer: for (const n of adjacent) {
      for (const key of n.links) {
        if (nodes.length > pageSize) break outer
        const target = all.get(key)
        if (target && !visible.has(key)) {
          nodes.push(describe(target))
          visible.add(key)
        }
      }
    }
  }
  const chain =
    nodes.length === 3 && !nodes[0].links.has(nodes[2].key) && !nodes[2].links.has(nodes[0].key)
  const positions = nodes.map((_, i) => {
    if (nodes.length === 2) return { x: i ? 71 : 29, y: i ? 41 : 59 }
    if (chain) return { x: 18 + 32 * i, y: i === 1 ? 32 : 63 }
    if (!i) return { x: 50, y: 50 }
    const step = (2 * Math.PI) / (nodes.length - 1)
    const angle = (i - 1) * step - (nodes.length === 3 ? 0 : Math.PI / 2)
    return { x: 50 + 32 * Math.cos(angle), y: 50 + 36 * Math.sin(angle) }
  })
  const connected = (n: GraphNode, m: GraphNode) => n.links.has(m.key) || m.links.has(n.key)
  const highlighted = nodes.find((node) => node.key === hover)
  return (
    <section
      className="rd-graph"
      aria-label={t('Граф объектов и источников', 'Objects and sources graph')}
    >
      <div className="rd-graph-layout" data-small={nodes.length < 4}>
        <svg
          className="rd-graph-edges"
          viewBox="0 0 100 100"
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          {nodes.map((node, i) =>
            nodes
              .slice(0, i)
              .map(
                (other, j) =>
                  connected(node, other) && (
                    <line
                      key={i + '-' + j}
                      data-highlight={node === highlighted || other === highlighted}
                      data-source={node.type === 'source' || other.type === 'source'}
                      x1={positions[i].x}
                      y1={positions[i].y}
                      x2={positions[j].x}
                      y2={positions[j].y}
                      vectorEffect="non-scaling-stroke"
                    />
                  ),
              ),
          )}
        </svg>
        {nodes.map((node, i) => {
          const Icon = node.icon
          return (
            <button
              key={node.key}
              type="button"
              className={'rd-graph-node' + (i === 0 ? ' rd-graph-center' : '')}
              style={{ left: positions[i].x + '%', top: positions[i].y + '%' }}
              data-type={node.type}
              data-dim={!!highlighted && node !== highlighted && !connected(highlighted, node)}
              data-hint={node.label + ' · ' + node.caption}
              onPointerEnter={() => setHover(node.key)}
              onPointerLeave={() => setHover('')}
              onClick={node.activate}
            >
              <span className="rd-graph-icon">
                <Icon size={17} aria-hidden="true" />
              </span>
              <strong>{node.label}</strong>
              <small>{node.caption}</small>
            </button>
          )
        })}
      </div>
      {!!sources.length && (
        <div className="object-graph-sources">
          <h3>{t('Источники', 'Sources')}</h3>
          {sources.map((source) => (
            <button key={source.entry.id} onClick={() => jump(source)}>
              <ArrowUpRight size={14} />
              <span>{source.entry.title}</span>
            </button>
          ))}
        </div>
      )}
      {pages > 1 && (
        <div className="rd-graph-pagination">
          <button type="button" disabled={page === 0} onClick={() => setOffset(page - 1)}>
            {t('Назад', 'Previous')}
          </button>
          <span aria-live="polite">
            {page + 1} / {pages}
          </span>
          <button type="button" disabled={page >= pages - 1} onClick={() => setOffset(page + 1)}>
            {t('Далее', 'Next')}
          </button>
        </div>
      )}
    </section>
  )
}

type ObjectsFilters = {
  mode: 'timeline' | 'cloud' | 'graph'
  filter: string
  query: string
  active?: string
}
let objectsFilters: ObjectsFilters = { mode: 'timeline', filter: 'all', query: '' }
const objectViews = [
  { key: 'timeline', Icon: List, label: () => t('Лента', 'Timeline') },
  { key: 'cloud', Icon: Shapes, label: () => t('Облако', 'Cloud') },
  { key: 'graph', Icon: Network, label: () => t('Граф', 'Graph') },
] as const

type ObjectDialog = { kind: 'create' } | { kind: 'edit' | 'remove'; occurrence: TopicOccurrence }

export function ObjectsView({ s, open }: { s: Snapshot; open: (id: string, at?: number) => void }) {
  const [mode, setMode] = useState(objectsFilters.mode)
  const [filter, setFilter] = useState(objectsFilters.filter)
  const [query, setQuery] = useState(objectsFilters.query)
  const [active, setActive] = useState(objectsFilters.active)
  const [inspected, setInspected] = useState<{ key: string; occurrence?: TopicOccurrence }>()
  const [dialog, setDialog] = useState<ObjectDialog>()
  const history = useRef<{ key: string; occurrence?: TopicOccurrence }[]>([])
  const [historyIndex, setHistoryIndex] = useState(-1)
  const [removing, setRemoving] = useState(false)
  const language = locale()
  const index = useMemo(
    () => objectIndex(s.entries, s.prefs),
    [s.entries, s.prefs.showTasks, s.prefs.showObjects],
  )
  const customTypes = useMemo(() => typeOptions(customTypeNames(s.entries)), [s.entries])
  const validFilter = customTypes.some(({ key }) => key === filter) || !filter.startsWith('custom:')
  const filterKey =
    validFilter && filter !== 'open' && (s.prefs.showTasks || filter !== 'task') ? filter : 'all'
  const needle = normalizeTopicText(query)
  const visible = useMemo(
    () =>
      index.occurrences.filter(
        ({ entry, topic }) =>
          (filterKey === 'all' || filterKey === topicTypeKey(topic)) &&
          (!needle ||
            normalizeTopicText(
              [
                topic.title,
                topic.description ?? '',
                topic.customType ?? '',
                ...(topic.evidence ?? []).map(({ quote }) => quote),
                entry.title,
              ].join(' '),
            ).includes(needle)),
      ),
    [index, filterKey, needle],
  )
  const groups = useMemo(() => {
    const keys = new Set(visible.map(({ topic }) => topicKey(topic)))
    return [...keys].map((key) => index.groups.get(key)!)
  }, [index, visible])
  const focus = (active && index.groups.get(active)) || groups[0]
  const inspector = inspected ? index.groups.get(inspected.key) : undefined
  const displayed =
    inspector?.occurrences.find(
      ({ entry, topic }) =>
        entry.id === inspected?.occurrence?.entry.id && topic.id === inspected.occurrence.topic.id,
    ) ?? inspector?.primary
  const types = [
    ...builtInTopicTypes
      .filter(
        (key) =>
          (key !== 'task' || s.prefs.showTasks) &&
          (key !== 'fact' || index.occurrences.some(({ topic }) => topic.type === 'fact')),
      )
      .map((key) => ({ key, name: objectLabels[key] })),
    ...customTypes,
  ]
  useEffect(() => {
    objectsFilters = { mode, filter: filterKey, query, active }
  }, [mode, filterKey, query, active])

  const days = useMemo(() => {
    const dayLabels = new Intl.DateTimeFormat(language, {
      day: 'numeric',
      month: 'long',
      year: 'numeric',
    })
    const buckets = new Map<string, TopicOccurrence[]>()
    for (const occurrence of visible) {
      const day = dayLabels.format(occurrence.when)
      const rows = buckets.get(day)
      if (rows) rows.push(occurrence)
      else buckets.set(day, [occurrence])
    }
    return [...buckets]
  }, [visible, language])

  function openSource({ entry, topic }: TopicOccurrence, evidence?: TopicEvidence) {
    const at = evidence?.at ?? topic.at
    const channel = evidence?.channel ?? topic.channel
    const hasSegment = Boolean(evidence) || hasTopicSegment(topic, entry)
    objectTarget = hasSegment ? { id: entry.id, at, channel } : undefined
    open(entry.id, hasSegment ? at : undefined)
  }

  function linkedGroups(group: TopicGroup) {
    return [...group.links]
      .map((key) => index.groups.get(key)!)
      .sort((a, b) => a.primary.topic.title.localeCompare(b.primary.topic.title, language))
  }

  function inspect(key: string, occurrence?: TopicOccurrence) {
    setActive(key)
    const next = { key, occurrence }
    if (history.current[historyIndex]?.key !== key) {
      history.current = [...history.current.slice(0, historyIndex + 1), next]
      setHistoryIndex(history.current.length - 1)
    }
    setInspected(next)
  }
  function go(delta: number) {
    const next = historyIndex + delta
    if (next < 0 || next >= history.current.length) return
    setHistoryIndex(next)
    setActive(history.current[next].key)
    setInspected(history.current[next])
  }
  function closeInspector() {
    setInspected(undefined)
    history.current = []
    setHistoryIndex(-1)
  }
  useEffect(() => {
    if (!inspected || dialog) return
    function navigate(event: KeyboardEvent) {
      if ((event.metaKey && event.key === '[') || (event.altKey && event.key === 'ArrowLeft')) {
        event.preventDefault()
        event.stopPropagation()
        go(-1)
      } else if ((event.metaKey && event.key === ']') || (event.altKey && event.key === 'ArrowRight')) {
        event.preventDefault()
        event.stopPropagation()
        go(1)
      }
    }
    function mouse(event: MouseEvent) {
      if (event.button !== 3 && event.button !== 4) return
      event.preventDefault()
      event.stopPropagation()
      go(event.button === 3 ? -1 : 1)
    }
    function suppressMouseNavigation(event: MouseEvent) {
      if (event.button === 3 || event.button === 4) event.preventDefault()
    }
    window.addEventListener('keydown', navigate, true)
    window.addEventListener('mouseup', mouse, true)
    window.addEventListener('mousedown', suppressMouseNavigation, true)
    return () => {
      window.removeEventListener('keydown', navigate, true)
      window.removeEventListener('mouseup', mouse, true)
      window.removeEventListener('mousedown', suppressMouseNavigation, true)
    }
  }, [inspected, dialog, historyIndex])

  async function save(topic: Topic) {
    const occurrence = dialog?.kind === 'edit' ? dialog.occurrence : undefined
    const saved = await saveTopic(occurrence, topic)
    if (!saved) return false
    if (!occurrence) {
      setQuery('')
      setFilter('all')
    }
    inspect(topicKey(topic), { entry: saved, topic, when: saved.createdAt + topic.at })
    return true
  }

  async function remove(occurrence: TopicOccurrence) {
    if (removing) return
    setRemoving(true)
    try {
      if (!(await removeTopic(occurrence))) return
      setDialog(undefined)
      if (inspector?.occurrences.length === 1) setInspected(undefined)
    } finally {
      setRemoving(false)
    }
  }

  function occurrenceActions(occurrence: TopicOccurrence) {
    const { entry } = occurrence
    const locked = busy(entry) || s.analyzing.includes(entry.id)
    return (
      <div className="rd-object-actions">
        <IconButton
          label={t('Редактировать объект', 'Edit object')}
          disabled={locked}
          onClick={() => setDialog({ kind: 'edit', occurrence })}
        >
          <Pencil size={15} />
        </IconButton>
        <IconButton
          label={t('Удалить объект', 'Delete object')}
          disabled={locked}
          onClick={() => setDialog({ kind: 'remove', occurrence })}
        >
          <Trash2 size={15} />
        </IconButton>
      </div>
    )
  }

  function occurrenceRow(occurrence: TopicOccurrence) {
    const { entry, topic } = occurrence
    return (
      <li className="rd-timeline-row" key={entry.id + ':' + topic.id} data-done={!!topic.done}>
        <button className="rd-occurrence" onClick={() => inspect(topicKey(topic), occurrence)}>
          <ObjectSymbol topic={topic} />
          <span className="rd-topic-text">
            <strong>{topic.title}</strong>
            <span>
              {entry.objectRecord ? topicLabel(topic) : entry.title}
              {topic.channel && entry.kind !== 'dictation' && ' · ' + time(topic.at)}
              {topic.done && t(' · Выполнено', ' · Done')}
            </span>
          </span>
        </button>
        {!entry.objectRecord && (
          <IconButton
            label={t('Открыть источник', 'Open source') + ' · ' + entry.title}
            onClick={() => openSource(occurrence)}
          >
            <ArrowUpRight size={16} />
          </IconButton>
        )}
      </li>
    )
  }

  return (
    <article className="rd-page rd-objects-page">
      <header className="rd-object-toolbar">
        <div className="rd-tabs rd-views" aria-label={t('Представление', 'View')}>
          {objectViews.map(({ key, Icon, label }) => (
            <button key={key} aria-pressed={mode === key} onClick={() => setMode(key)} title={label()}>
              <Icon size={16} aria-hidden="true" />
              <span>{label()}</span>
            </button>
          ))}
        </div>
        <div className="rd-filters" data-filtered={filterKey !== 'all'}>
          <label className="rd-search">
            <Search size={16} aria-hidden="true" />
            <input
              aria-label={t('Поиск по объектам и записям', 'Search objects and recordings')}
              placeholder={t('Поиск', 'Search')}
              type="search"
              value={query}
              onChange={(event) => {
                setQuery(event.target.value)
                setActive(undefined)
              }}
            />
          </label>
          <Select
            className="rd-object-type-filter"
            aria-label={t('Тип объекта', 'Object type')}
            title={types.find(({ key }) => key === filterKey)?.name ?? t('Все типы', 'All types')}
            value={filterKey}
            onChange={(event) => {
              setFilter(event.target.value)
              setActive(undefined)
            }}
          >
            <option value="all">{t('Все типы', 'All types')}</option>
            {types.map(({ key, name }) => (
              <option key={key} value={key}>
                {name}
              </option>
            ))}
          </Select>
          <button
            className="primary rd-create-object"
            onClick={() => setDialog({ kind: 'create' })}
            aria-label={t('Добавить объект', 'Add object')}
            title={t('Добавить объект', 'Add object')}
          >
            <Plus size={16} aria-hidden="true" />
            <span>{t('Добавить', 'Add')}</span>
          </button>
        </div>
      </header>

      {!visible.length && (
        <div className="empty objects-empty">
          <Wave large />
          <h2>
            {index.occurrences.length
              ? t('Ничего не найдено', 'No results')
              : t('Объектов пока нет', 'No objects yet')}
          </h2>
          <p>
            {index.occurrences.length
              ? t('По этим фильтрам ничего не найдено.', 'Nothing matches these filters.')
              : t(
                  'Добавьте объект вручную или запустите анализ записи.',
                  'Add an object or analyze a recording.',
                )}
          </p>
          <button className="primary rd-create-object" onClick={() => setDialog({ kind: 'create' })}>
            <Plus size={16} aria-hidden="true" />
            {t('Добавить объект', 'Add object')}
          </button>
        </div>
      )}

      {mode === 'timeline' &&
        days.map(([day, occurrences]) => (
          <section key={day} className="rd-day">
            <h2>{day}</h2>
            <ul className="rd-timeline">{occurrences.map(occurrenceRow)}</ul>
          </section>
        ))}

      {mode === 'cloud' && !!groups.length && (
        <div className="rd-cloud">
          {types.map(({ key, name }) => {
            const nodes = groups.filter(({ primary }) => topicTypeKey(primary.topic) === key)
            if (!nodes.length) return null
            return (
              <section key={key} className="rd-cloud-cluster">
                <h2>{name}</h2>
                <div className="rd-cloud-nodes">
                  {nodes.map((node) => {
                    const sources = topicSources(node).length
                    return (
                      <button
                        key={node.key}
                        className="rd-cloud-node"
                        onClick={() => inspect(node.key)}
                      >
                        <span>{node.primary.topic.title}</span>
                        {sources > 0 && <small aria-label={mentionCount(sources)}>{sources}</small>}
                      </button>
                    )
                  })}
                </div>
              </section>
            )
          })}
        </div>
      )}

      {mode === 'graph' && focus && !!groups.length && (
        <div className="rd-graph-section">
          <Select
            className="rd-graph-picker"
            value={focus.key}
            aria-label={t('Объект в центре графа', 'Graph focus')}
            onChange={(event) => setActive(event.target.value)}
          >
            {(groups.includes(focus) ? groups : [focus, ...groups]).map(({ key, primary }) => (
              <option key={key} value={key}>
                {primary.topic.title} · {topicLabel(primary.topic)}
              </option>
            ))}
          </Select>
          <ObjectGraph
            key={focus.key}
            group={focus}
            linked={linkedGroups(focus)}
            all={index.groups}
            select={inspect}
            jump={openSource}
            inspect={() => inspect(focus.key)}
          />
        </div>
      )}

      {inspector && displayed && !dialog && (
        <Modal title={displayed.topic.title} close={closeInspector}>
          <div className="rd-object-inspector object-detail-sheet">
            <nav className="object-detail-nav" aria-label={t('История объектов', 'Object history')}>
              <button
                disabled={historyIndex <= 0}
                onClick={() => go(-1)}
                aria-keyshortcuts="Meta+[ Alt+ArrowLeft"
              >
                {t('← Назад', '← Back')}
              </button>
              <button
                disabled={historyIndex >= history.current.length - 1}
                onClick={() => go(1)}
                aria-keyshortcuts="Meta+] Alt+ArrowRight"
              >
                {t('Вперёд →', 'Forward →')}
              </button>
              <span>{mentionCount(topicSources(inspector).length)}</span>
            </nav>
            <div className="rd-object-meta">
              <ObjectSymbol topic={displayed.topic} />
              <span>
                {topicLabel(displayed.topic)}
                {displayed.topic.done && t(' · Выполнено', ' · Done')}
              </span>
              {occurrenceActions(displayed)}
            </div>
            {displayed.topic.type === 'task' &&
              (displayed.topic.scheduledAt || displayed.topic.assignee || displayed.topic.priority) && (
                <div className="rd-task-meta">
                  {displayed.topic.scheduledAt && (
                    <span>
                      <CalendarClock size={14} />
                      {new Date(displayed.topic.scheduledAt).toLocaleString(locale(), {
                        dateStyle: 'medium',
                        timeStyle: 'short',
                      })}
                    </span>
                  )}
                  {displayed.topic.priority && (
                    <span>
                      {t('Приоритет: ', 'Priority: ')}
                      {displayed.topic.priority === 'high'
                        ? t('Высокий', 'High')
                        : displayed.topic.priority === 'raised'
                          ? t('Повышенный', 'Elevated')
                          : displayed.topic.priority === 'low'
                            ? t('Низкий', 'Low')
                            : t('Обычный', 'Normal')}
                    </span>
                  )}
                  {displayed.topic.assignee && (
                    <span>
                      <User size={14} />
                      {displayed.topic.assignee}
                    </span>
                  )}
                </div>
              )}
            {displayed.topic.description && (
              <p className="rd-object-description">{displayed.topic.description}</p>
            )}
            {inspector.links.size > 0 && (
              <section>
                <h3>{t('Связи', 'Links')}</h3>
                <div className="object-linked-grid">
                  {linkedGroups(inspector).map(({ key, primary }) => (
                    <button className="rd-cloud-node" key={key} onClick={() => inspect(key)}>
                      <ObjectSymbol topic={primary.topic} />
                      <span>
                        {primary.topic.title}
                        <small>{topicLabel(primary.topic)}</small>
                      </span>
                    </button>
                  ))}
                </div>
              </section>
            )}
            {topicSources(inspector).length > 0 && (
              <section>
                <h3>{t('Источники', 'Sources')}</h3>
                <ul className="rd-timeline rd-source-list">
                  {topicSources(inspector).map((occurrence) => {
                    const { entry, topic } = occurrence
                    const evidence = topic.evidence ?? []
                    return (
                      <li key={entry.id + ':' + topic.id}>
                        <div className="rd-source-title">
                          <button onClick={() => openSource(occurrence)}>
                            <ArrowUpRight size={15} aria-hidden="true" />
                            <span>{entry.title}</span>
                            {topic.channel && evidence.length === 0 && entry.kind !== 'dictation' && (
                              <time>{time(topic.at)}</time>
                            )}
                          </button>
                          {displayed !== occurrence && occurrenceActions(occurrence)}
                        </div>
                        {evidence.map((quote) => (
                          <button
                            key={quote.channel + ':' + quote.at}
                            className="rd-evidence"
                            onClick={() => openSource(occurrence, quote)}
                          >
                            {entry.kind !== 'dictation' && <time>{time(quote.at)}</time>}
                            <span>{quote.quote}</span>
                          </button>
                        ))}
                      </li>
                    )
                  })}
                </ul>
              </section>
            )}
          </div>
        </Modal>
      )}

      {(dialog?.kind === 'create' || dialog?.kind === 'edit') && (
        <TopicEditor
          prefs={s.prefs}
          entry={dialog.kind === 'edit' ? dialog.occurrence.entry : undefined}
          topic={dialog.kind === 'edit' ? dialog.occurrence.topic : undefined}
          entries={s.entries}
          close={() => setDialog(undefined)}
          save={save}
        />
      )}
      {dialog?.kind === 'remove' && (
        <Modal
          title={t('Удалить объект?', 'Delete object?')}
          close={() => {
            if (!removing) setDialog(undefined)
          }}
        >
          <div className="rd-form">
            <p>
              {dialog.occurrence.topic.title}
              {!dialog.occurrence.entry.objectRecord && ' · ' + dialog.occurrence.entry.title}
            </p>
            <div className="actions">
              <button className="secondary" disabled={removing} onClick={() => setDialog(undefined)}>
                {t('Отмена', 'Cancel')}
              </button>
              <button
                className="primary"
                disabled={removing}
                onClick={() => void remove(dialog.occurrence)}
              >
                {t('Удалить', 'Delete')}
              </button>
            </div>
          </div>
        </Modal>
      )}
    </article>
  )
}
