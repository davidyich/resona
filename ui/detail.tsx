import { TranscribeButton } from './transcribe-button'
import type { MeetingModel } from '../speech/types'
import { modelNames } from './common'
import { Suggestions, pendingItems } from './suggestions'
import { validWebLink } from '../desktop/materials'
import { MaterialAction, FileThumbnail } from './materials'
import { useBrowserNavigation } from './navigation'
import { editParagraph, transcriptGroups } from './transcript'
import { Select, Range, DateTime, Segments } from './controls'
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
  List,
  Monitor,
  Network,
  Shapes,
  X,
  Pause,
  Play,
  Plus,
  Sparkles,
  Trash2,
  Mic,
} from 'lucide-react'
import {
  objectLabels,
  topicName,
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
  maxTopicAliases,
  maxTopicTitle,
  topicAliases,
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
import { TaskFields, TaskStatus } from './task-fields'
import { ObjectRelations } from './object-relations'
import './objects.css'
import { saveTopic } from './topic-actions'
import { TopicTypes } from './topic-types'
import { TopicSymbol, typeSelectIcons } from './topic-symbol'
import { ObjectGraph } from './objects-map'
import { ObjectDelete } from './objects-delete'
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
export type ObjectPath = { entryId: string; topicId: string }[]
export type DetailNavigation = { back: () => boolean; forward: () => boolean }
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
    return entry.kind === 'meeting' ? t('Мой микрофон', 'My microphone') : t('Микрофон', 'Microphone')
  return t('Системный звук', 'System audio')
}

function speakerName(segment: Segment, entry: Entry) {
  return channelName(segment.channel, entry)
}
function dateInput(ms: number) {
  const local = new Date(ms)
  return new Date(ms - local.getTimezoneOffset() * 60_000).toISOString().slice(0, 16)
}

function DateEditor({
  entry,
  close,
  save,
}: {
  entry: Entry
  close: () => void
  save: (patch: Patch) => void
}) {
  const [start, setStart] = useState(dateInput(entry.createdAt))
  function submit(event: FormEvent) {
    event.preventDefault()
    const value = new Date(start).getTime()
    if (!Number.isFinite(value)) return
    const patch: Patch = {}
    if (start !== dateInput(entry.createdAt)) {
      patch.createdAt = value
      if (typeof entry.endedAt === 'number') patch.endedAt = entry.endedAt + value - entry.createdAt
    }
    save(patch)
    close()
  }
  return (
    <Modal title={t('Дата и время', 'Date and time')} close={close}>
      <form className="rd-form" onSubmit={submit}>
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
  return (
    entry.segments.length > 0 &&
    (Boolean(topic.channel) || (topic.origin !== 'manual' && !topic.noteQuote))
  )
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
  remove,
  navigation,
  jumpToSource,
  locked = false,
  close,
  save,
}: {
  prefs: Snapshot['prefs']
  entry?: Entry
  topic?: Topic
  row?: number
  initialType?: string
  initialSchedule?: number
  entries: Entry[]
  locked?: boolean
  remove?: () => void
  jumpToSource?: () => void
  navigation?: {
    openSource: (item: TopicOccurrence, evidence?: TopicEvidence) => void
    inspect: (key: string, occurrence?: TopicOccurrence) => void
    back?: () => void
    forward?: () => void
  }
  close: () => void
  save: (topic: Topic) => boolean | Promise<boolean>
}) {
  const sources = entry?.objectRecord ? undefined : entry
  const [type, setType] = useState(topic ? topicTypeKey(topic) : (initialType ?? 'term'))
  const [customType, setCustomType] = useState('')
  const [title, setTitle] = useState(topic?.title ?? '')
  const [url, setUrl] = useState(topic?.url ?? '')
  const [description, setDescription] = useState(topic?.description ?? '')
  const [aliases, setAliases] = useState((topic?.aliases ?? []).join(', '))
  const [progress, setProgress] = useState<Pick<Topic, 'done' | 'inProgress' | 'status'>>({
    done: topic?.done ?? false,
    inProgress: topic?.inProgress,
    status: topic?.status,
  })
  const [taskValid, setTaskValid] = useState(true)
  const initialFields = useRef<
    Pick<Topic, 'scheduledAt' | 'durationMinutes' | 'priority' | 'assignee' | 'tags'>
  >({
    scheduledAt: topic?.scheduledAt ?? initialSchedule,
    durationMinutes: topic?.durationMinutes,
    priority: topic?.priority,
    assignee: topic?.assignee,
    tags: topic?.tags,
  })
  const [taskFields, setTaskFields] = useState(initialFields.current)
  const [related, setRelated] = useState(topic?.related ?? [])
  const [created, setCreated] = useState<Topic[]>([])
  const persisted = useRef(new Set<string>())
  const [saving, setSaving] = useState(false)
  const names = customTypeNames(entries, prefs.topicStyles)
  if (topic?.customType && !names.includes(topic.customType)) names.push(topic.customType)
  const labels = typeOptions(names)
  const index = useMemo(
    () => objectIndex(entries, prefs),
    [entries, prefs.showObjects, prefs.showTasks],
  )
  const group = topic ? index.groups.get(topicKey(topic)) : undefined
  const catalog = [...index.groups.values()].filter((group) => group.key !== (topic && topicKey(topic)))
  // Use the canonical occurrence ID for the combobox, retaining unknown or hidden links.
  const linked = related.map((id) => index.groups.get(index.byId.get(id) ?? '')?.primary.topic.id ?? id)
  const choices = [
    ...new Map(
      [...catalog.map((group) => group.primary.topic), ...created].map((object) => [object.id, object]),
    ).values(),
  ].sort((a, b) => a.title.localeCompare(b.title, locale()))
  const incoming = [...(group?.links ?? [])]
    .map((key) => index.groups.get(key)!.primary.topic)
    .filter(
      (target) =>
        !linked.includes(target.id) &&
        !topic?.related?.some((id) => index.byId.get(id) === topicKey(target)),
    )
  const dirty = !topic
    ? !!(
        title ||
        description ||
        aliases ||
        related.length ||
        customType ||
        differs(taskFields, initialFields.current)
      )
    : type !== topicTypeKey(topic) ||
      url !== (topic.url ?? '') ||
      title !== topic.title ||
      description !== (topic.description ?? '') ||
      aliases !== (topic.aliases ?? []).join(', ') ||
      progress.status !== topic.status ||
      progress.done !== !!topic.done ||
      progress.inProgress !== topic.inProgress ||
      differs(taskFields, initialFields.current) ||
      differs(related, topic.related ?? []) ||
      !taskValid
  const [navigationBlocked, setNavigationBlocked] = useState(false)
  function leave(action?: () => void) {
    if (!action || saving) return
    if (dirty) setNavigationBlocked(true)
    else action()
  }
  useBrowserNavigation((step) => {
    if (step === 'forward') leave(navigation?.forward)
    else leave(navigation?.back ?? close)
  }, true)
  const parsedAliases = topicAliases(aliases.split(','), title)
  const validAliases =
    parsedAliases.length <= maxTopicAliases &&
    parsedAliases.every((alias) => alias.length <= maxTopicTitle)
  const canSave =
    !locked &&
    validAliases &&
    (type !== 'link' || validWebLink(url.trim())) &&
    (type !== 'task' || taskValid) &&
    (!!title.trim() || (type === 'task' && (!!description.trim() || !!taskFields.tags?.length))) &&
    (type !== newCustomType || !!customType.trim())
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
      title: title.trim() || t('Новая задача', 'New task'),
      type: name ? 'custom' : (type as TopicType),
      ...(type === 'file' ? { file: topic?.file } : {}),
      ...(type === 'link' ? { url: url.trim() } : {}),
      noteQuote: topic?.noteQuote,
      customType: name,
      description: description.trim() || undefined,
      aliases: parsedAliases.length ? parsedAliases : undefined,
      at: topic?.at ?? sourceSegment?.start ?? 0,
      channel: topic?.channel ?? sourceSegment?.channel,
      ...(type === 'task' ? { ...progress, ...taskFields } : {}),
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
        <div className="object-editor-body">
          <fieldset disabled={saving || locked} className="object-editor-fields">
            <div className="object-editor-heading">
              <input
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
                required={type !== 'task'}
                autoFocus
              />
              <div className="object-editor-types">
                {type !== 'task' && (
                  <Select
                    aria-label={t('Тип объекта', 'Object type')}
                    disabled={type === 'file'}
                    {...typeSelectIcons(prefs.topicStyles, type)}
                    value={type}
                    onChange={(event) => setType(event.target.value)}
                  >
                    {builtInTopicTypes
                      .filter(
                        (value) =>
                          (value !== 'task' || prefs.showTasks) &&
                          (value !== 'file' || topic?.type === 'file') &&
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
                {type === 'task' && (
                  <TaskStatus topic={progress} statuses={prefs.taskStatuses} onChange={setProgress} />
                )}
                <IconButton label={t('Закрыть', 'Close')} onClick={close}>
                  <X size={18} />
                </IconButton>
              </div>
            </div>
            {type === 'link' && (
              <input
                aria-label={t('Адрес ссылки', 'Link URL')}
                type="url"
                required
                placeholder="https://"
                value={url}
                onChange={(event) => setUrl(event.target.value)}
                maxLength={4096}
              />
            )}
            {entry && topic && (topic.file || (type === 'link' && topic.url && topic.url === url)) && (
              <MaterialAction entryId={entry.id} topic={topic} />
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
            {type !== 'task' && (
              <input
                aria-label={t('Алиасы', 'Aliases')}
                placeholder={t('Алиасы через запятую', 'Aliases, separated by commas')}
                value={aliases}
                aria-invalid={!validAliases}
                onChange={(event) => setAliases(event.target.value)}
              />
            )}
            {!validAliases && (
              <small role="alert">
                {t(
                  `До ${maxTopicAliases} алиасов по ${maxTopicTitle} символов.`,
                  `Up to ${maxTopicAliases} aliases, ${maxTopicTitle} characters each.`,
                )}
              </small>
            )}
            {type === 'task' && (
              <TaskFields value={taskFields} onChange={setTaskFields} onValidityChange={setTaskValid} />
            )}
            {prefs.showObjects && (
              <ObjectRelations
                objects={choices}
                incoming={incoming}
                tasksEnabled={prefs.showTasks}
                inspect={
                  navigation ? (target) => leave(() => navigation.inspect(topicKey(target))) : undefined
                }
                created={created}
                value={[...new Set(linked)]}
                customTypes={names}
                styles={prefs.topicStyles}
                disabled={saving}
                onChange={(ids) => {
                  // Keep the original occurrence IDs for links that did not change.
                  const retained = related.filter((_, n) => ids.includes(linked[n]))
                  setRelated([...retained, ...ids.filter((id) => !linked.includes(id))])
                }}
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
            {sources && !navigation && (
              <details className="object-source-preview" aria-label={t('Источник', 'Source')}>
                <summary>{t('Источник', 'Source')}</summary>
                {jumpToSource && sourceSegment ? (
                  <button type="button" onClick={() => leave(jumpToSource)}>
                    <ArrowUpRight size={14} />
                    <strong>{sources.title}</strong>
                    <time>{time(topic?.at ?? sourceSegment.start)}</time>
                  </button>
                ) : (
                  <strong>{sources.title}</strong>
                )}
                {sourceSegment && <p>{sourceSegment.text}</p>}
                {topic?.noteQuote && (
                  <p>
                    {t('Из заметок во время записи', 'From recording notes')} · {topic.noteQuote}
                  </p>
                )}
              </details>
            )}
          </fieldset>
          {(navigation?.back || navigation?.forward) && (
            <nav className="object-detail-nav" aria-label={t('История объектов', 'Object history')}>
              <button
                type="button"
                disabled={!navigation.back || saving}
                onClick={() => leave(navigation.back)}
                aria-keyshortcuts="Meta+[ Alt+ArrowLeft"
              >
                {t('← Назад', '← Back')}
              </button>
              <button
                type="button"
                disabled={!navigation.forward || saving}
                onClick={() => leave(navigation.forward)}
                aria-keyshortcuts="Meta+] Alt+ArrowRight"
              >
                {t('Вперёд →', 'Forward →')}
              </button>
            </nav>
          )}

          {navigation && group && !!topicSources(group).length && (
            <details className="object-source-preview">
              <summary>{mentionCount(topicSources(group).length)}</summary>
              {topicSources(group).map((item) => {
                const selected = item.entry.id === entry?.id && item.topic.id === topic?.id
                const preview =
                  selected && !item.topic.evidence?.length ? sourceSegment?.text : undefined
                return (
                  <div key={item.entry.id + ':' + item.topic.id}>
                    <button type="button" onClick={() => leave(() => navigation.openSource(item))}>
                      <ArrowUpRight size={14} />
                      <strong>{item.entry.title}</strong>
                      {item.topic.channel && item.entry.kind !== 'dictation' && (
                        <time>{time(item.topic.at)}</time>
                      )}
                    </button>
                    {!selected && (
                      <button
                        type="button"
                        className="object-source-occurrence"
                        onClick={() => leave(() => navigation.inspect(group.key, item))}
                      >
                        <ObjectSymbol
                          styles={prefs.topicStyles}
                          topic={item.topic}
                          entryId={item.entry.id}
                        />
                        {item.topic.title}
                      </button>
                    )}
                    {preview && <p>{preview}</p>}
                    {item.topic.noteQuote && (
                      <p>
                        {t('Из заметок во время записи', 'From recording notes')} ·{' '}
                        {item.topic.noteQuote}
                      </p>
                    )}
                    {item.topic.evidence?.map((quote, i) => (
                      <button
                        key={i}
                        className="object-source-quote"
                        type="button"
                        onClick={() => leave(() => navigation.openSource(item, quote))}
                      >
                        {item.entry.kind !== 'dictation' && <time>{time(quote.at)}</time>}
                        <span>{quote.quote}</span>
                      </button>
                    ))}
                  </div>
                )
              })}
            </details>
          )}
          {locked && (
            <p role="status">
              {t(
                'Редактирование доступно после обработки записи.',
                'Editing will be available after the recording is processed.',
              )}
            </p>
          )}
        </div>
        {navigationBlocked && dirty && (
          <p role="status">
            {t('Сначала сохраните изменения или отмените их.', 'Save or cancel your changes first.')}
          </p>
        )}
        <div className="actions">
          {remove && (
            <IconButton
              className="object-delete"
              label={
                type === 'task'
                  ? t('Удалить задачу', 'Delete task')
                  : t('Удалить объект', 'Delete object')
              }
              disabled={saving || locked}
              onClick={() => leave(remove)}
            >
              <Trash2 size={16} />
            </IconButton>
          )}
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

function TranscriptParagraph({
  segments,
  readOnly,
  change,
  save,
}: {
  segments: Segment[]
  readOnly: boolean
  change: (segments: Segment[]) => void
  save: () => void
}) {
  const original = useRef(segments)
  const [typing, setTyping] = useState<string>()
  const text = dictationText(segments)
  return (
    <textarea
      className="rd-paragraph"
      aria-label={t('Текст реплики · ', 'Segment text · ') + time(segments[0].start)}
      readOnly={readOnly}
      rows={1}
      value={typing ?? text}
      onFocus={() => {
        original.current = segments
      }}
      onChange={(event) => {
        const value = event.currentTarget.value
        setTyping(value)
        change(value.trim() ? editParagraph(original.current, value) : original.current)
      }}
      onBlur={() => setTyping(undefined)}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing || readOnly) return
        if (event.key === 'Escape') {
          event.preventDefault()
          event.stopPropagation()
          if (typing !== undefined) change(original.current)
          event.currentTarget.blur()
        } else if (
          event.key === 'Enter' ||
          ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's')
        ) {
          event.preventDefault()
          event.currentTarget.blur()
          if (event.metaKey || event.ctrlKey) save()
        }
      }}
    />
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
  const [mode, setMode] = useState<'replace' | 'append'>('replace')
  const append = mode === 'append'
  const [candidate, setCandidate] = useState('')
  const [working, setWorking] = useState(false)
  async function submit(event: FormEvent) {
    event.preventDefault()
    if (!instruction.trim() || working) return
    setWorking(true)
    const result = await call<string>({
      op: 'rewrite',
      id,
      notes,
      mode,
      instruction: instruction.trim(),
    })
    setWorking(false)
    if (result?.trim()) setCandidate(result.trim())
  }
  return (
    <Modal title={t('Правка заметки с ИИ', 'Edit note with AI')} close={close}>
      <form className="rd-form" onSubmit={submit}>
        <Segments
          label={t('Действие с заметкой', 'Note action')}
          value={mode}
          disabled={working}
          options={[
            { id: 'replace', label: t('Изменить текст', 'Edit text') },
            { id: 'append', label: t('Добавить блок', 'Add a block') },
          ]}
          onChange={(next) => {
            if (next !== mode) {
              setMode(next)
              setCandidate('')
            }
          }}
        />
        <label>
          <textarea
            aria-label={
              append
                ? t('Что добавить?', 'What should we add?')
                : t('Что изменить?', 'What should change?')
            }
            autoFocus
            value={instruction}
            rows={2}
            placeholder={
              append
                ? t(
                    'Например, составь список следующих шагов по встрече',
                    'For example, list the next steps from this meeting',
                  )
                : t(
                    'Например, сократи текст и выдели решения',
                    'For example, shorten the note and highlight decisions',
                  )
            }
            onChange={(event) => {
              setInstruction(event.target.value)
              setCandidate('')
            }}
            disabled={working}
          />
        </label>
        {candidate && (
          <div className="rd-preview">
            {notes && !append && (
              <section>
                <h3>{t('Текущий текст', 'Current text')}</h3>
                <div>{notes}</div>
              </section>
            )}
            <section>
              <h3>
                {append
                  ? t('В конце заметки', 'At the end of the note')
                  : t('Предложение ИИ', 'AI suggestion')}
              </h3>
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
                const separator = notes.endsWith('\n') ? '\n' : '\n\n'
                apply(
                  append && notes
                    ? notes + (notes.endsWith('\n\n') ? '' : separator) + candidate
                    : candidate,
                )
                close()
              }}
            >
              {append
                ? t('Добавить в конец', 'Append to note')
                : t('Применить к черновику', 'Apply to draft')}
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
  | { kind: 'date' | 'rewrite' | 'delete' }
  | { kind: 'transcribe'; model: MeetingModel }
  | { kind: 'topic'; topic?: Topic; row?: number }

export function Detail({
  setupModel,
  s,
  e,
  back,
  at,
  dock,
  review,
  openSource,
  channel,
  navigation,
}: {
  s: Snapshot
  e: Entry
  back: () => void
  at: number
  dock?: ReactNode
  review?: boolean
  openSource: (id: string) => void
  channel?: Channel
  setupModel: () => void
  navigation?: Ref<DetailNavigation>
}) {
  const [dockHost, setDockHost] = useState<HTMLElement | null>(null)
  useEffect(() => setDockHost(document.getElementById('detail-dock')), [])
  const sourceMeetings = useMemo(() => {
    if (!e.summarySources?.length) return []
    const byId = new Map(
      s.entries.filter((item) => item.kind === 'meeting').map((item) => [item.id, item]),
    )
    return e.summarySources.flatMap((id) => byId.get(id) ?? [])
  }, [e.summarySources, s.entries])
  const notesFirst = e.kind !== 'dictation' && (s.prefs.autoIndex || !!e.analysisSummary)
  const [draft, setDraft] = useState(() => drafts.get(e.id))
  const [saved, setSaved] = useState<Entry>()
  const [saving, setSaving] = useState(false)
  const [dialog, setDialog] = useState<Dialog | null>(null)
  const [editing, setEditing] = useState(false)
  const [deleting, setDeleting] = useState<Topic>()
  const [seekRequest, setSeekRequest] = useState(0)
  const followedRequest = useRef(0)
  const [tab, setTab] = useState<Tab>(() => {
    if (review && pendingItems(e, s).length) return 'objects'
    if (at >= 0 && e.segments.length) return 'transcript'
    return notesFirst ||
      (!e.segments.length && !!(e.notes || e.recordingNotes)) ||
      (e.kind === 'note' && !e.tracks.length)
      ? 'notes'
      : 'transcript'
  })
  const [selected, setSelected] = useState(-1)
  const player = useRef<PlayerHandle>(null)
  const target = useRef<HTMLDivElement>(null)
  const followedAt = useRef<number | undefined>(undefined)
  const base = saved && saved.updatedAt > e.updatedAt ? saved : e
  const entry = draft ? { ...base, ...draft.patch } : base
  // Freeze paragraph boundaries while editing, even if a paragraph grows past
  // the normal reading limit. Reflow only after save or discard.
  const sourceSegments = draft?.base.segments ?? entry.segments
  const transcript = useMemo(() => transcriptGroups(sourceSegments), [sourceSegments])
  const { showObjects, showTasks } = s.prefs
  const pending = pendingItems(base, s)
  const topics = entry.objects.filter(
    (topic) => topicEnabled(s.prefs, topic) || topic.file || topic.url,
  )
  const hasMaterials = topics.some((topic) => topic.file || topic.url)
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
    setTab('transcript')
    setSeekRequest((n) => n + 1)
    setSelected(segmentIndex(entry.segments, at, channel))
    player.current?.seek(at)
  }, [at, channel, e.id, entry.segments])
  useEffect(() => {
    if (seekRequest === followedRequest.current) return
    followedRequest.current = seekRequest
    if (selected >= 0) target.current?.scrollIntoView({ block: 'nearest' })
  }, [seekRequest, selected])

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
  async function rename(value: string) {
    setEditing(false)
    const title = value.trim()
    if (!title || title === entry.title) return
    if (draft) return stage({ title })
    setSaving(true)
    const updated = await call<Entry>({
      op: 'save',
      id: e.id,
      revision: base.updatedAt,
      patch: { title },
    })
    setSaving(false)
    if (updated) setSaved(updated)
    else stage({ title })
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
  const objectJump = useRef<{
    topicId: string
    editor: boolean
    scroll: number
    returned: boolean
  } | null>(null)
  function followTopic(topic: Topic, editor = false) {
    objectJump.current = {
      topicId: topic.id,
      editor,
      scroll: document.querySelector('main > .scroll')?.scrollTop ?? 0,
      returned: false,
    }
    close()
    jump(topic.at, topic.channel)
  }
  useImperativeHandle(navigation, () => ({
    back() {
      const previous = objectJump.current
      if (!previous || previous.returned || tab !== 'transcript' || !(showObjects || showTasks))
        return false
      previous.returned = true
      setTab('objects')
      const topic = topics.find((item) => item.id === previous.topicId)
      if (previous.editor && topic) setDialog({ kind: 'topic', topic })
      requestAnimationFrame(() =>
        document.querySelector('main > .scroll')?.scrollTo(0, previous.scroll),
      )
      return true
    },
    forward() {
      const previous = objectJump.current
      if (!previous?.returned || tab !== 'objects') return false
      const topic = topics.find((item) => item.id === previous.topicId)
      if (!topic) return false
      followTopic(topic, previous.editor)
      return true
    },
  }))
  function jump(at: number, channel?: Channel) {
    player.current?.seek(at)
    const row = segmentIndex(entry.segments, at, channel)
    if (row >= 0) {
      setSelected(row)
      setSeekRequest((n) => n + 1)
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
          <div className="rd-heading-actions">
            {(hasAudio || busy(e)) && (
              <TranscribeButton
                s={s}
                recording
                primary={!entry.segments.length}
                setup={setupModel}
                disabled={locked || saving || !!draft}
                onRun={(model) => {
                  if (entry.segments.length) setDialog({ kind: 'transcribe', model })
                  else void call({ op: 'transcribe', id: e.id, model })
                }}
                label={
                  busy(e)
                    ? t('Обработка…', 'Processing…')
                    : entry.segments.length
                      ? t('Расшифровать снова', 'Transcribe again')
                      : t('Расшифровать', 'Transcribe')
                }
              />
            )}
            {!!entry.segments.length && (
              <button
                className={entry.analysisSummary ? 'secondary' : 'primary'}
                disabled={locked || saving || !!draft}
                onClick={() => void analyze()}
              >
                <Sparkles size={14} />
                {analyzing ? t('Анализируем…', 'Analyzing…') : t('Анализ с ИИ', 'Analyze with AI')}
              </button>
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
        <div className="rd-title">
          <h1>
            {editing ? (
              <textarea
                rows={1}
                className="rd-title-edit"
                aria-label={t('Название записи', 'Recording title')}
                autoFocus
                defaultValue={entry.title}
                onFocus={(event) => event.target.select()}
                onBlur={(event) => void rename(event.currentTarget.value)}
                onKeyDown={(event) => {
                  if (event.nativeEvent.isComposing) return
                  if (event.key === 'Escape') {
                    event.preventDefault()
                    event.currentTarget.value = entry.title
                    event.currentTarget.blur()
                  }
                  if (event.key === 'Enter') {
                    event.preventDefault()
                    event.currentTarget.blur()
                  }
                }}
              />
            ) : (
              <button
                type="button"
                className="rd-title-edit"
                disabled={saving}
                onClick={() => setEditing(true)}
                data-hint={t('Изменить название', 'Edit title')}
              >
                {entry.title}
              </button>
            )}
          </h1>
        </div>
      </header>

      {!!sourceMeetings.length && (
        <details className="summary-meetings">
          <summary>
            {t('Встречи в выжимке', 'Meetings in this summary')} · {sourceMeetings.length}
          </summary>
          {sourceMeetings.map((item) => (
            <button key={item.id} onClick={() => openSource(item.id)}>
              <time>
                {new Date(item.createdAt).toLocaleString(locale(), {
                  day: 'numeric',
                  month: 'short',
                  hour: '2-digit',
                  minute: '2-digit',
                })}
              </time>
              {item.title}
            </button>
          ))}
        </details>
      )}
      {hasAudio && <Player entry={e} initialAt={at} handle={player} language={uiLanguage()} />}
      {!hasAudio && e.tracks.length > 0 && (
        <p className="rd-muted" role="status">
          {t('Аудио недоступно на этом устройстве.', 'Audio is unavailable on this device.')}
        </p>
      )}
      {e.incompleteAudio === true && (
        <p className="rd-muted" role="status">
          {t(
            'Импортирован весь доступный звук. Проверьте последние секунды записи.',
            'All available audio was imported. Check the last few seconds of the recording.',
          )}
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
              ['objects', showObjects || hasMaterials ? t('Объекты', 'Objects') : t('Задачи', 'Tasks')],
            ] as const
          )
            .filter(([id]) => id !== 'objects' || showObjects || showTasks || hasMaterials)
            .map(([id, label]) => (
              <button
                key={id}
                type="button"
                aria-pressed={tab === id}
                onClick={() => {
                  if (tab !== id) objectJump.current = null
                  setTab(id)
                }}
              >
                {label}
                {id === 'objects' && pending.length > 0 && (
                  <span
                    className="rd-pending-count"
                    aria-label={t('Предложений', 'Suggestions') + ' ' + pending.length}
                  >
                    {pending.length}
                  </span>
                )}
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
          {tab === 'objects' && (showObjects || showTasks) && (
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
        </div>
      </div>

      {tab === 'transcript' && (
        <section aria-label={t('Расшифровка', 'Transcript')}>
          {entry.segments.length ? (
            <div className="rd-segments">
              {transcript.map(({ segment, first: row, last }) => {
                const LabelIcon = segment.channel === 'mic' ? Mic : Monitor
                return (
                  <div
                    key={row}
                    ref={selected >= row && selected <= last ? target : undefined}
                    className="rd-segment"
                    data-selected={selected >= row && selected <= last}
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
                      <span className="rd-channel" data-source={segment.channel}>
                        <LabelIcon size={13} />
                        {speakerName(segment, entry)}
                      </span>
                      <TranscriptParagraph
                        segments={entry.segments.slice(row, last + 1)}
                        readOnly={saving || locked}
                        change={(replacement) => {
                          const segments = entry.segments.slice()
                          segments.splice(row, replacement.length, ...replacement)
                          stage({ segments })
                        }}
                        save={() => void save()}
                      />
                    </div>
                    <div className="rd-row-tools">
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

      {tab === 'notes' && entry.recordingNotes?.trim() && (
        <section className="recording-context">
          <div>
            <strong>{t('Заметки во время записи', 'Notes taken during recording')}</strong>
            <p>{entry.recordingNotes}</p>
          </div>
          <CopyText text={entry.recordingNotes} />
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
                saving ||
                !!draft?.patch.segments ||
                (!entry.notes.trim() && !entry.recordingNotes?.trim() && !entry.segments.length)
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
            showObjects || hasMaterials
              ? t('Объекты записи', 'Recording objects')
              : t('Задачи записи', 'Recording tasks')
          }
        >
          {topics.length ? (
            <ul className="rd-topics">
              {topics.map((topic) => {
                const row = hasTopicSegment(topic, entry)
                  ? segmentIndex(entry.segments, topic.at, topic.channel)
                  : -1
                return (
                  <li key={topic.id} data-done={Boolean(topic.done)}>
                    {topic.type === 'task' ? (
                      <TaskStatus
                        checkbox
                        statuses={s.prefs.taskStatuses}
                        topic={topic}
                        disabled={saving}
                        onChange={(patch) => putTopic({ ...topic, ...patch })}
                      />
                    ) : (
                      <ObjectSymbol styles={s.prefs.topicStyles} entryId={entry.id} topic={topic} />
                    )}
                    <button
                      className="rd-topic-text rd-topic-open"
                      disabled={saving}
                      onClick={() => setDialog({ kind: 'topic', topic })}
                    >
                      <strong>{topic.title}</strong>
                      <span>{topicLabel(topic)}</span>
                    </button>
                    <div className="rd-topic-actions">
                      {row >= 0 && entry.kind !== 'dictation' && (
                        <button
                          className="rd-timestamp"
                          onClick={() => followTopic(topic)}
                          data-hint={segmentLabel(entry, entry.segments[row])}
                        >
                          {time(topic.at)}
                        </button>
                      )}
                      <IconButton
                        label={
                          topic.type === 'task'
                            ? t('Удалить задачу', 'Delete task')
                            : t('Удалить объект', 'Delete object')
                        }
                        disabled={saving}
                        onClick={() => setDeleting(topic)}
                      >
                        <Trash2 size={14} />
                      </IconButton>
                    </div>
                  </li>
                )
              })}
            </ul>
          ) : pending.length ? null : (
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
          {pending.length > 0 && (
            <Suggestions
              key={pending.map((item) => item.id).join(',')}
              entry={base}
              topics={pending}
              locked={locked || saving}
              unsaved={!!draft}
            />
          )}
        </section>
      )}

      {dialog?.kind === 'date' && <DateEditor entry={entry} close={close} save={stage} />}
      {deleting && (
        <ObjectDelete
          item={{ entry, topic: deleting, when: entry.createdAt + deleting.at }}
          close={() => setDeleting(undefined)}
          remove={() => {
            stage({ objects: entry.objects.filter((item) => item.id !== deleting.id) })
            return true
          }}
        />
      )}
      {dialog?.kind === 'topic' && (
        <TopicEditor
          prefs={s.prefs}
          initialType={!showObjects ? 'task' : undefined}
          entry={entry}
          topic={dialog.topic}
          jumpToSource={
            dialog.topic && hasTopicSegment(dialog.topic, entry)
              ? () => followTopic(dialog.topic!, true)
              : undefined
          }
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
                  void call({ op: 'transcribe', id: e.id, model: dialog.model })
                }}
              >
                {t('Расшифровать', 'Transcribe')} · {modelNames[dialog.model]}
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
              <button className="primary danger" onClick={() => void remove()}>
                {t('Удалить', 'Delete')}
              </button>
            </div>
          </div>
        </Modal>
      )}
      {dockHost && createPortal(<div className="rd-dock">{dock}</div>, dockHost)}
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

function ObjectSymbol({
  topic,
  entryId,
  styles,
}: {
  topic: Topic
  entryId: string
  styles: Snapshot['prefs']['topicStyles']
}) {
  if (
    topic.file &&
    (topic.file.mime.startsWith('image/') || !styles.some((item) => item.key === 'file'))
  )
    return <FileThumbnail file={topic.file} entryId={entryId} />
  return (
    <span className="rd-topic-symbol" data-type={topic.type}>
      <TopicSymbol typeKey={topicTypeKey(topic)} styles={styles} />
    </span>
  )
}

type ObjectsFilters = {
  mode: 'timeline' | 'graph'
  filter: string
}
let objectsFilters: ObjectsFilters = { mode: 'timeline', filter: 'all' }
const objectViews = [
  { key: 'timeline', Icon: List, label: () => t('Лента', 'Timeline') },
  { key: 'graph', Icon: Network, label: () => t('Граф', 'Graph') },
] as const

type ObjectDialog = { kind: 'create' | 'types' } | { kind: 'remove'; occurrence: TopicOccurrence }

export function ObjectsView({
  s,
  open,
  restore,
}: {
  s: Snapshot
  open: (id: string, at?: number, channel?: Channel, path?: ObjectPath) => void
  restore?: ObjectPath
}) {
  const [mode, setMode] = useState(objectsFilters.mode)
  const [filter, setFilter] = useState(objectsFilters.filter)
  const [dialog, setDialog] = useState<ObjectDialog>()
  const [history, setHistory] = useState<TopicOccurrence[]>(() =>
    (restore ?? []).flatMap(({ entryId, topicId }) => {
      const entry = s.entries.find((row) => row.id === entryId)
      const topic = entry?.objects.find((item) => item.id === topicId && topicEnabled(s.prefs, item))
      return entry && topic ? [{ entry, topic, when: entry.createdAt + topic.at }] : []
    }),
  )
  const [historyIndex, setHistoryIndex] = useState(history.length - 1)
  // Freeze the source revision while editing. A concurrent sync must not rebase a draft silently.
  const displayed = history[historyIndex]
  const language = locale()
  const index = useMemo(
    () => objectIndex(s.entries, s.prefs),
    [s.entries, s.prefs.showTasks, s.prefs.showObjects],
  )
  const customTypes = useMemo(
    () => typeOptions(customTypeNames(s.entries, s.prefs.topicStyles)),
    [s.entries, s.prefs.topicStyles],
  )
  const validFilter = customTypes.some(({ key }) => key === filter) || !filter.startsWith('custom:')
  const filterKey =
    validFilter && filter !== 'open' && (s.prefs.showTasks || filter !== 'task') ? filter : 'all'
  const visible = useMemo(
    () =>
      index.occurrences.filter(({ topic }) => filterKey === 'all' || filterKey === topicTypeKey(topic)),
    [index, filterKey],
  )
  const groups = useMemo(() => {
    const keys = new Set(visible.map(({ topic }) => topicKey(topic)))
    return [...keys].map((key) => index.groups.get(key)!)
  }, [index, visible])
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
    objectsFilters = { mode, filter: filterKey }
  }, [mode, filterKey])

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
    const path = history.slice(0, historyIndex + 1).map((item) => ({
      entryId: item.entry.id,
      topicId: item.topic.id,
    }))
    open(entry.id, hasSegment ? at : undefined, channel, path)
  }

  function inspect(key: string, occurrence = index.groups.get(key)?.primary) {
    if (!occurrence) return
    setDialog(undefined)
    setHistory([...history.slice(0, historyIndex + 1), occurrence])
    setHistoryIndex(historyIndex + 1)
  }

  function closeInspector() {
    setHistory([])
    setHistoryIndex(-1)
    setDialog(undefined)
  }

  async function save(topic: Topic) {
    if (!(await saveTopic(displayed, topic))) return false
    if (!displayed) {
      setFilter('all')
    }
    return true
  }

  const locked = ({ entry }: TopicOccurrence) => busy(entry) || s.analyzing.includes(entry.id)
  function requestRemoval(occurrence: TopicOccurrence) {
    closeInspector()
    setDialog({ kind: 'remove', occurrence })
  }

  function occurrenceRow(occurrence: TopicOccurrence) {
    const { entry, topic } = occurrence
    return (
      <li className="rd-timeline-row" key={entry.id + ':' + topic.id} data-done={!!topic.done}>
        {topic.type === 'task' && (
          <TaskStatus
            checkbox
            statuses={s.prefs.taskStatuses}
            topic={topic}
            disabled={locked(occurrence)}
            onChange={(patch) => void saveTopic(occurrence, { ...topic, ...patch, origin: 'manual' })}
          />
        )}
        <button className="rd-occurrence" onClick={() => inspect(topicKey(topic), occurrence)}>
          {(topic.type !== 'task' || s.prefs.topicStyles.some((item) => item.key === 'task')) && (
            <ObjectSymbol styles={s.prefs.topicStyles} topic={topic} entryId={entry.id} />
          )}
          <span className="rd-topic-text">
            <strong>{topic.title}</strong>
            <span>
              {entry.objectRecord ? topicLabel(topic) : entry.title}
              {topic.channel && entry.kind !== 'dictation' && ' · ' + time(topic.at)}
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
        <IconButton
          className="object-delete"
          label={
            topic.type === 'task'
              ? t('Удалить задачу', 'Delete task')
              : t('Удалить объект', 'Delete object')
          }
          disabled={locked(occurrence)}
          onClick={() => requestRemoval(occurrence)}
        >
          <Trash2 size={15} />
        </IconButton>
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
          <button
            type="button"
            className="type-settings"
            aria-label={t('Типы объектов', 'Object types')}
            data-hint={t('Типы объектов', 'Object types')}
            onClick={() => setDialog({ kind: 'types' })}
          >
            <Shapes size={16} aria-hidden />
            <span>{t('Типы', 'Types')}</span>
          </button>
          <Select
            className="rd-object-type-filter"
            {...typeSelectIcons(s.prefs.topicStyles, filterKey)}
            aria-label={t('Тип объекта', 'Object type')}
            title={types.find(({ key }) => key === filterKey)?.name ?? t('Все типы', 'All types')}
            value={filterKey}
            onChange={(event) => {
              setFilter(event.target.value)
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

      {mode === 'graph' && !!groups.length && (
        <ObjectGraph
          groups={groups}
          inspect={inspect}
          label={topicLabel}
          styles={s.prefs.topicStyles}
        />
      )}
      {dialog?.kind === 'types' && (
        <TopicTypes
          s={s}
          close={closeInspector}
          changed={(from, to) => {
            if (filterKey === from) setFilter(to)
          }}
        />
      )}
      {(dialog?.kind === 'create' || displayed) && (
        <TopicEditor
          key={displayed ? displayed.entry.id + ':' + displayed.topic.id : 'create'}
          prefs={s.prefs}
          entry={displayed?.entry}
          topic={displayed?.topic}
          initialType={['all', 'file', 'fact'].includes(filterKey) ? undefined : filterKey}
          entries={s.entries}
          close={closeInspector}
          save={save}
          locked={!!displayed && locked(displayed)}
          remove={displayed ? () => requestRemoval(displayed) : undefined}
          navigation={
            displayed
              ? {
                  openSource,
                  inspect,
                  back: historyIndex > 0 ? () => setHistoryIndex(historyIndex - 1) : undefined,
                  forward:
                    historyIndex + 1 < history.length
                      ? () => setHistoryIndex(historyIndex + 1)
                      : undefined,
                }
              : undefined
          }
        />
      )}
      {dialog?.kind === 'remove' && <ObjectDelete item={dialog.occurrence} close={closeInspector} />}
    </article>
  )
}
