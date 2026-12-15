import { summaryPromptFor, t, type UiLanguage } from './i18n'
import type { KeysIssue, KeyPrivacyPane } from './key-access'
export type LibraryProtection = 'plain' | 'recovered' | 'system'
export type Kind = 'meeting' | 'note' | 'dictation'
export type Channel = 'system' | 'mic'
export type Model = import('../speech/types').ModelId
export const noSpeechMessage = 'Речь не распознана. Проверьте уровень звука и язык.'
export type Provider = 'openai' | 'polza' | 'openrouter' | 'deepseek'
export const objectLabels = {
  get person() {
    return t('Люди', 'People')
  },
  get project() {
    return t('Проекты', 'Projects')
  },
  get term() {
    return t('Термины', 'Terms')
  },
  get fact() {
    return t('Факты', 'Facts')
  },
  get task() {
    return t('Задачи', 'Tasks')
  },
  get file() {
    return t('Файлы', 'Files')
  },
  get link() {
    return t('Веб-ссылки', 'Web links')
  },
  get custom() {
    return t('Свой тип', 'Custom type')
  },
} as const
export type TopicType = keyof typeof objectLabels
export function topicName(type: TopicType) {
  return {
    person: t('Человек', 'Person'),
    project: t('Проект', 'Project'),
    term: t('Термин', 'Term'),
    fact: t('Факт', 'Fact'),
    task: t('Задача', 'Task'),
    file: t('Файл', 'File'),
    link: t('Веб-ссылка', 'Web link'),
    custom: t('Свой тип', 'Custom type'),
  }[type]
}
export type TopicEvidence = { at: number; channel: Channel; quote: string }
export interface RecordingFile {
  id: string
  name: string
  size: number
  mime: string
  /** Only present in the live recorder's view. Never part of the sync manifest. */
  preview?: string
}
export const maxRecordingNotes = 12000
export const maxRecordingFiles = 20
export const maxRecordingFileBytes = 32 * 1024 * 1024
export const maxRecordingPreviewBytes = 64 * 1024
export type AttachmentInput = { path: string } | { name: string; bytes: Uint8Array }
export interface Topic {
  file?: RecordingFile
  url?: string
  noteQuote?: string
  channel?: Channel
  id: string
  type: TopicType
  title: string
  at: number
  done?: boolean
  inProgress?: boolean
  status?: string
  scheduledAt?: number
  durationMinutes?: number
  priority?: 'low' | 'normal' | 'raised' | 'high'
  assignee?: string
  tags?: string[]
  customType?: string
  description?: string
  aliases?: string[]
  related?: string[]
  origin?: 'manual' | 'analysis'
  evidence?: TopicEvidence[]
}
export interface Segment {
  turnStart?: boolean
  speaker?: number
  channel: Channel
  start: number
  end: number
  text: string
}
export interface Track {
  name: string
  channel: Channel
  start: number
  samples: number
}
export interface Entry {
  [key: string]: unknown
  id: string
  kind: Kind
  titleSource?: 'default' | 'manual' | 'ai'
  createdAt: number
  updatedAt: number
  title: string
  notes: string
  recordingNotes?: string
  tracks: Track[]
  segments: Segment[]
  objects: Topic[]
  suggestions?: Topic[]
  objectRecord?: true
  analysisSummary?: string
  originalDictation?: string
  duration: number
  status: 'recording' | 'importing' | 'processing' | 'ready' | 'pending' | 'failed'
  dayKey?: string
  digestKey?: string
  summarySources?: string[]
  endedAt?: number
  incompleteAudio?: boolean
  message?: string
  deleted?: boolean
  syncConflictOf?: string
  source?: string
}
export type Secrets = Record<Provider | 'token' | 'passphrase', string>
export const defaultPrompt = summaryPromptFor('en')
export type Probe = Model | 'provider' | 'assistant' | 'cleanup' | 'github'
export type ProbeResult = { ok: boolean; message: string }
export interface CalendarEvent {
  id: string
  title: string
  start: number
  end: number
  recurrence?: {
    frequency: 'daily' | 'weekly' | 'monthly' | 'yearly'
    interval: number
    weekdays?: number[]
    monthDays?: number[]
    ordinal?: -1 | 0 | 1 | 2 | 3 | 4
    end: { type: 'never' } | { type: 'date'; date: string } | { type: 'count'; count: number }
  }
  exceptions?: Record<string, Pick<CalendarEvent, 'title' | 'start' | 'end'> | null>
}
export const sections = ['all', 'dictation', 'calendar', 'tasks', 'objects', 'vocabulary'] as const
export type LibrarySection = (typeof sections)[number]
export const sectionFlags = {
  dictation: 'showDictations',
  calendar: 'showCalendar',
  tasks: 'showTasks',
  objects: 'showObjects',
  vocabulary: 'showVocabulary',
} as const
export function validSectionOrder(order: unknown): order is LibrarySection[] {
  return (
    Array.isArray(order) &&
    order.length === sections.length &&
    sections.every((id) => order.includes(id))
  )
}
export function visibleSections(prefs: Preferences) {
  return prefs.sectionOrder.filter((id) => id === 'all' || prefs[sectionFlags[id]])
}
export const accents = ['green', 'blue', 'pink', 'purple', 'orange', 'red'] as const
export function normalizeAccent(value: unknown): (typeof accents)[number] {
  if (value === 'yellow') return 'orange'
  // Previous lime users keep a bright green palette.
  if (value === 'lime') return 'green'
  return accents.find((accent) => accent === value) ?? 'blue'
}
export const periods = ['daily', 'weekly'] as const
export type Period = (typeof periods)[number]
export type Schedule = {
  enabled: boolean
  since: number
  time: string
  weekday: number
  provider: Provider
  model: string
  effort?: Effort
  prompt: string
}
const schedule = (): Schedule => ({
  enabled: false,
  since: 0,
  time: '18:00',
  weekday: 5,
  provider: 'openai',
  model: '',
  prompt: '',
})
export type Effort = 'auto' | 'none' | 'low' | 'medium' | 'high'
export function effortChoices(provider: Provider, model: string): Effort[] {
  if (provider === 'deepseek' && /^deepseek-v4/i.test(model)) return ['auto', 'none', 'low', 'high']
  if (provider === 'openrouter') return ['auto', 'none', 'low', 'medium', 'high']
  if (provider === 'openai' && /^gpt-6(?:[.-]|$)/i.test(model) && !/-(chat|pro)/i.test(model))
    return ['auto', 'none', 'low', 'medium', 'high']
  if (provider === 'openai' && /^(gpt-[56]|o[134])/i.test(model) && !/-(chat|pro|luna)/i.test(model))
    return ['auto', 'low', 'medium', 'high']
  return ['auto']
}
export const defaults = {
  sectionOrder: [...sections],
  uiLanguage: 'en' as UiLanguage,
  showObjects: false,
  markdownObjects: false,
  showVocabulary: true,
  showTasks: true,
  topicStyles: [] as import('./topic-types').TopicStyle[],
  taskStatuses: [] as { id: string; name: string }[],
  showCalendar: true,
  showDictations: true,
  calendarView: 'day' as 'day' | 'week',
  events: [] as CalendarEvent[],
  summaryPrompt: defaultPrompt,
  analysisPrompt: '',
  cleanupPrompt: '',
  schedules: { daily: schedule(), weekly: schedule() },
  effort: { openai: 'auto', openrouter: 'auto', deepseek: 'auto', polza: 'auto' } as Record<
    Provider,
    Effort
  >,
  meeting: 'whisper' as import('../speech/types').MeetingModel,
  autoTranscribe: true,
  dictation: 'parakeet' as 'parakeet' | 'gigaam' | 'gigaam4',
  dictationCleanup: false,
  cleanupProvider: 'openai' as Provider,
  cleanupModel: 'gpt-6-luna',
  cloudModel: 'whisper-1' as 'whisper-1' | 'gpt-transcribe',
  silence: true,
  quietMinutes: 5,
  separate: true,
  micId: '',
  pinned: true,
  voiceNotesEnabled: true,
  quitToTray: true,
  glass: false,
  theme: 'system' as 'system' | 'light' | 'dark',
  accent: 'blue' as (typeof accents)[number],
  vocabulary: [] as import('./vocabulary').VocabularyEntry[],
  language: 'auto' as 'auto' | 'ru' | 'en',
  hotkey: '',
  handsFreeHotkey: '',
  meetingKeys: { start: '', pause: '', stop: '' },
  listen: true,
  autoIndex: false,
  objectMode: 'review' as 'off' | 'review' | 'automatic',
  assistantEnabled: false,
  assistantEffort: { openai: 'auto', openrouter: 'auto', deepseek: 'auto', polza: 'auto' } as Record<
    Provider,
    Effort
  >,
  assistantProvider: 'openai' as Provider,
  assistantModel: 'gpt-4.1-mini',
  assistantModels: {
    openai: 'gpt-4.1-mini',
    openrouter: 'openai/gpt-4.1-mini',
    polza: 'openai/gpt-4.1-mini',
    deepseek: 'deepseek-v4-flash',
  },
  cliEnabled: false,
  provider: 'openai' as Provider,
  models: {
    openai: 'gpt-4.1-mini',
    openrouter: 'openai/gpt-4.1-mini',
    polza: 'openai/gpt-4.1-mini',
    deepseek: 'deepseek-v4-flash',
  },
  repo: '',
  encrypted: true,
  audio: false,
  autoSync: false,
  syncMinutes: 2,
  onboarded: false,
  modelsReviewed: false,
}
export type Preferences = typeof defaults
export type Settings = Preferences & { keys: Secrets }
export interface CaptureState {
  entryId?: string
  kind: Kind
  paused: boolean
  elapsed: number
  mic: number
  system: number
  handsFree: boolean
  starting: boolean
  quiet?: number
}
export type SourceApp = { pid: number; name: string }
export type AudioInput = SourceApp & { mic: boolean; apps?: SourceApp[] }
export interface ImportStatus {
  phase: 'reading' | 'waiting' | 'transcribing' | 'analyzing' | 'stopping' | 'stopped' | 'complete'
  total: number
  completed: number
  ready: number
  pending: number
  failed: number
  retryable: number
  file: string
  entryId?: string
  issues: { file: string; message: string }[]
  model?: Preferences['meeting']
}
export interface Snapshot {
  revision: number
  appVersion: string
  imports?: ImportStatus
  recordMode: 'meeting' | 'note'
  input: AudioInput
  entries: Entry[]
  media: string[]
  active: CaptureState | null
  prefs: Preferences
  keys: Record<keyof Secrets, boolean>
  permissions: {
    mic: string
    system: string
    keys: boolean
    hook: boolean
    issue?: KeysIssue
    keyPane?: KeyPrivacyPane
  }
  verified: { mic: boolean; system: boolean }
  signal: { mic: boolean; system: boolean }
  mac: boolean
  outsideApplications: boolean
  canUninstall?: boolean
  libraryPath: string
  startup: import('./startup').StartupState
  libraryProtection: LibraryProtection
  markdownError?: boolean
  transcriptError?: boolean
  models: { id: Model; installed: boolean; bytes: number }[]
  downloads: Partial<Record<Model, number>>
  downloadSpeeds?: Partial<Record<Model, number>>
  syncing: boolean
  setupAccess?: boolean
  syncText: string
  lastSync?: { pulled: number; pushed: number; time: number }
  syncFailed: boolean
  notice: string
  queue: string[]
  progress: Record<string, number>
  summarizing?: boolean
  analyzing: string[]
}
// A visible library receives recordings again only when a record or media changes.
export type WindowState = Omit<Snapshot, 'entries' | 'media' | 'revision'>
export type AccessState = Pick<
  Snapshot,
  'mac' | 'outsideApplications' | 'permissions' | 'verified' | 'signal'
> & {
  prefs: Pick<Preferences, 'hotkey' | 'handsFreeHotkey'> &
    Partial<Pick<Preferences, 'listen' | 'micId'>>
}
export type BootState =
  | ({ phase: 'setup'; language: UiLanguage; resumeAccess?: boolean } & AccessState)
  | ({ phase: 'locked'; language: UiLanguage } & AccessState)
  | {
      phase: 'opening'
      error: string
      language: UiLanguage
      mac: boolean
      libraryProtection: LibraryProtection
    }

export type SupportPage = 'help' | 'updates'
export type UpdateState = {
  installed: string
  phase:
    | 'idle'
    | 'checking'
    | 'current'
    | 'available'
    | 'downloading'
    | 'ready'
    | 'verifying'
    | 'installing'
    | 'error'
  installation?: 'restart' | 'manual'
  latest?: string
  preview?: boolean
  notes?: string
  name?: string
  bytes?: number
  percent?: number
  issue?: 'access' | 'network' | 'package' | 'checksum' | 'disk' | 'install'
}

export type Command =
  | { op: 'recordingDraft'; id: string; title?: string; notes?: string }
  | { op: 'attachFiles'; id: string; files: AttachmentInput[] }
  | { op: 'pickAttachments' | 'discardRecording'; id: string }
  | { op: 'removeAttachment' | 'attachmentPreview' | 'exportAttachment'; id: string; fileId: string }
  | { op: 'openLink'; id: string; topicId: string }
  | { op: 'openReleaseLink'; url: string }
  | { op: 'changeTopicType'; revision: number; change: import('./topic-types').TopicTypeChange }
  | { op: 'setStartup'; enabled: boolean }
  | { op: 'startupSettings' | 'openLibraryFolder' | 'chooseLibraryFolder' | 'windowsApps' }
  | { op: 'moveLibrary'; destination: string }
  | { op: 'eraseData'; confirmation: string }
  | { op: 'guide'; doc: 'GUIDE' | 'INSTALL' }
  | {
      op: 'updates'
      action: 'status' | 'whatsNew' | 'check' | 'download' | 'cancel' | 'open' | 'releases' | 'forget'
    }
  | { op: 'setupAccess'; language: UiLanguage }
  | { op: 'microphone'; id: string }
  | { op: 'dictationShortcut'; value: string; mode?: 'hold' | 'handsFree' }
  | { op: 'stopImports' | 'dismissImports' }
  | { op: 'transcribeImports'; model?: Preferences['meeting'] }
  | { op: 'import'; kind?: 'meeting' | 'note' }
  | { op: 'dropFiles'; paths: string[]; kind: 'note' | 'meeting' }
  | {
      op:
        | 'snapshot'
        | 'boot'
        | 'restart'
        | 'quit'
        | 'stop'
        | 'keep'
        | 'pause'
        | 'microphones'
        | 'apps'
        | 'sync'
        | 'dismiss'
        | 'permissions'
        | 'captureDictation'
        | 'cancelDictationCapture'
        | 'keyboardSettings'
        | 'dictate'
        | 'check'
        | 'moveToApplications'
        | 'revealApp'
    }
  | {
      op: 'connectSync'
      repo: string
      token: string
      encrypted: boolean
      passphrase: string
      audio: boolean
      autoSync: boolean
      syncMinutes?: number
      existing: boolean
    }
  | { op: 'cleanupModels'; uninstall?: boolean }
  | { op: 'mini'; anchor?: { x: number; y: number; width: number; height: number } }
  | { op: 'uiLanguage'; value: UiLanguage }
  | { op: 'unlock'; password?: string }
  | { op: 'libraryEncryption'; enabled: boolean; password?: string }
  | { op: 'copyLibraryPassword' }
  | { op: 'libraryPassword' }
  | { op: 'initialize'; language?: UiLanguage; skip?: boolean }
  | { op: 'repairAccess'; what: 'keys' | 'system' | 'mic'; issue?: 'input' | 'accessibility' }
  | { op: 'access'; what: 'mic' | 'system' | 'keys' }
  | { op: 'summary'; day: string; ai: boolean }
  | { op: 'captureKeys'; active: boolean }
  | { op: 'sourcePlacement' }
  | { op: 'expand'; active: boolean }
  | { op: 'library'; access?: boolean }
  | { op: 'recordMode'; value: 'meeting' | 'note' }
  | { op: 'window'; action: 'hide' | 'minimize' | 'maximize' }
  | { op: 'input'; input: AudioInput; micId?: string }
  | {
      op: 'start'
      kind: Exclude<Kind, 'dictation'>
      pid: number
      mic: boolean
      source: string
      apps?: SourceApp[]
    }
  | { op: 'settings'; prefs: Partial<Preferences>; keys?: Partial<Secrets> }
  | {
      op: 'probe'
      target: Probe
      prefs: Preferences
      keys: Partial<Secrets>
      useLibraryPassword?: boolean
    }
  | { op: 'copyPhrase'; value?: string }
  | { op: 'reviewObjects'; id: string; revision: number; accepted: string[]; rejected: string[] }
  | { op: 'search'; query: string }
  | { op: 'ask'; question: string; history: { role: 'user' | 'assistant'; content: string }[] }
  | { op: 'createObject'; object: Topic; fromAssistant?: boolean }
  | { op: 'install' | 'cancelInstall' | 'removeModel'; id: Model }
  | {
      op: 'save'
      id: string
      patch: Partial<Pick<Entry, 'title' | 'notes' | 'segments' | 'objects' | 'createdAt' | 'endedAt'>>
      revision: number
    }
  | { op: 'delete'; id: string; revision?: number }
  | { op: 'cancelJob'; id: string; phase: 'transcribing' | 'analyzing' }
  | { op: 'transcribe'; id: string; model?: Preferences['meeting'] }
  | { op: 'index'; id: string }
  | { op: 'rewrite'; id: string; notes: string; instruction: string; mode?: 'append' | 'replace' }
export interface Bridge {
  attachFiles(id: string, files: File[]): Promise<void>
  importDropped(files: File[], kind: 'note' | 'meeting'): Promise<void>
  invoke(cmd: Command): Promise<unknown>
  onSupport(cb: (page: SupportPage) => void): () => void
  onUpdates(cb: (state: UpdateState) => void): () => void
  onOpenAccess(cb: () => void): () => void
  onProgress(cb: (progress: Record<string, number>) => void): () => void
  onDownloads(cb: (state: Pick<Snapshot, 'downloads' | 'downloadSpeeds'>) => void): () => void
  onBoot(cb: (state: BootState) => void): () => void
  onState(
    cb: (s: Snapshot | WindowState | import('./library-updates').EntryChanges) => void,
  ): () => void
  onLevel(cb: (s: CaptureState) => void): () => void
}
export function entry(kind: Kind, title: string, source: string): Entry {
  const time = Date.now()
  return {
    id: crypto.randomUUID(),
    title,
    kind,
    source,
    createdAt: time,
    updatedAt: time,
    notes: '',
    tracks: [],
    segments: [],
    objects: [],
    duration: 0,
    status: 'recording',
  }
}
export const dictationText = (segments: Segment[]) =>
  segments
    .map((segment) => segment.text)
    .join(' ')
    .replace(/\s+/g, ' ')
    .trim()
export const transcript = (e: Entry) =>
  e.kind === 'dictation' ? dictationText(e.segments) : e.segments.map((s) => s.text).join(' ')
export const byTime = (a: Segment, b: Segment) => a.start - b.start || a.end - b.end
