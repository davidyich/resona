import mark from '../assets/mark.json'
import { t, locale, translateMessage } from '../desktop/i18n'
import { useEffect, useLayoutEffect, useRef, type ReactNode, type ButtonHTMLAttributes } from 'react'
import { AudioLines, Video, Mic, Check, X, Copy, Play, Pause, FileUp } from 'lucide-react'
import type { Bridge, Command, Entry, TopicType } from '../desktop/domain'
import { SummaryIcon, entryKind, summaryLabel, importHint } from './entry-label'
declare global {
  interface Window {
    resona: Bridge
  }
}
export const compact = location.hash === '#mini'
export const kindName = {
  get note() {
    return t('Заметки', 'Notes')
  },
  get meeting() {
    return t('Встречи', 'Meetings')
  },
  get dictation() {
    return t('Диктовки', 'Dictations')
  },
}
export const icons = { note: Mic, meeting: Video, dictation: AudioLines, summary: SummaryIcon }
export const singular = {
  get note() {
    return t('Заметка', 'Note')
  },
  get meeting() {
    return t('Встреча', 'Meeting')
  },
  get dictation() {
    return t('Диктовка', 'Dictation')
  },
}
export function sourceName(e: Entry) {
  const source = e.source ?? ''
  switch (source) {
    case 'Микрофон':
      return t(source, 'Microphone')
    case 'Весь компьютер':
      return t(source, 'All system audio')
    case 'Импорт':
      return t(source, 'Import')
    case 'Выжимка с ИИ':
      return t(source, 'AI summary')
    case 'Выжимка за день':
      return t(source, 'Daily summary')
    default:
      return source
  }
}
export const modelNames = {
  silero: 'Silero VAD',
  whisper: 'Whisper Large v3',
  whisperTurbo: 'Whisper Turbo',
  whisperSmall: 'Whisper Small',
  parakeet: 'Parakeet Ultra',
  gigaam: 'GigaAM v3',
  gigaam4: 'GigaAM v4',
  sortformer: 'Sortformer',
  openai: 'OpenAI API',
}
export function modelSize(bytes: number) {
  const gb = bytes >= 1e9
  const value = bytes / (gb ? 1e9 : 1e6)
  return (
    new Intl.NumberFormat(locale(), { maximumFractionDigits: gb || value < 10 ? 2 : 0 }).format(value) +
    '\u00a0' +
    (gb ? t('ГБ', 'GB') : t('МБ', 'MB'))
  )
}
// Detaching a playing element alone can keep its decoder and protocol stream alive.
export function useAudioPlayer(source?: string) {
  const ref = useRef<HTMLAudioElement>(null)
  useLayoutEffect(() => {
    const audio = ref.current
    if (!audio) return
    return () => {
      audio.pause()
      audio.removeAttribute('src')
      audio.load()
    }
  }, [source])
  return ref
}
export const providers = {
  openai: 'OpenAI',
  openrouter: 'OpenRouter',
  polza: 'Polza AI',
  deepseek: 'DeepSeek',
}
export const types: TopicType[] = ['person', 'project', 'term', 'fact', 'task']
export function time(ms: number) {
  const n = Math.floor(ms / 1000),
    pad = (v: number) => String(v).padStart(2, '0')
  return (
    (n >= 3600 ? Math.floor(n / 3600) + ':' : '') + pad(Math.floor(n / 60) % 60) + ':' + pad(n % 60)
  )
}
export const stamp = (n: number) =>
  new Date(n).toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
export const date = (n: number) =>
  new Date(n).toLocaleDateString(locale(), {
    day: 'numeric',
    month: 'long',
    year: new Date(n).getFullYear() === new Date().getFullYear() ? undefined : 'numeric',
  })
export const busy = (e: Entry) => ['processing', 'recording', 'importing'].includes(e.status)
export function toast(message: string) {
  window.dispatchEvent(new CustomEvent('toast', { detail: translateMessage(message) }))
}
export async function call<T = void>(cmd: Command, onError: (message: string) => void = toast) {
  try {
    return (await window.resona.invoke(cmd)) as T
  } catch (error) {
    onError(
      String(error)
        .replace(/^.*?Error: (?:Error calling remote method 'resona': )?(?:Error: )?/, '')
        .replace(/^Error invoking remote method 'resona': Error: /, ''),
    )
    return undefined
  }
}
export const act = (cmd: Command) => () => void call(cmd)
export function IconButton({
  label,
  children,
  title,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { label: string }) {
  return (
    <button
      type="button"
      aria-label={label}
      data-hint={title || label}
      {...rest}
      className={'icon ' + (rest.className ?? '')}
    >
      {children}
    </button>
  )
}
export function PlaybackButton({
  playing,
  label,
  children,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { playing: boolean; label: string }) {
  return (
    <button
      type="button"
      {...rest}
      className={'play ' + (rest.className ?? '')}
      aria-label={label}
      data-hint={label}
      aria-pressed={playing}
    >
      {playing ? <Pause size={13} fill="currentColor" /> : <Play size={13} fill="currentColor" />}
      {children}
    </button>
  )
}
export function CopyText({ text }: { text: string }) {
  return (
    <IconButton
      label={t('Копировать текст', 'Copy text')}
      onClick={() =>
        navigator.clipboard.writeText(text).then(
          () => toast(t('Текст скопирован', 'Text copied')),
          () => toast(t('Буфер обмена недоступен', 'Clipboard unavailable')),
        )
      }
    >
      <Copy />
    </IconButton>
  )
}
export function Toggle({
  checked,
  onChange,
  label,
  disabled = false,
}: {
  checked: boolean
  onChange: (b: boolean) => void
  label: string
  disabled?: boolean
}) {
  return (
    <button
      type="button"
      className="toggle"
      role="switch"
      aria-label={label}
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
    >
      <i />
    </button>
  )
}
export function Modal({
  title,
  header,
  children,
  close,
}: {
  title: string
  header?: ReactNode
  children: ReactNode
  close: () => void
}) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    dialog.querySelector<HTMLInputElement>('[data-initial-field]')?.focus({ preventScroll: true })
    return () => dialog.close()
  }, [])
  return (
    <dialog
      ref={ref}
      aria-label={title}
      onCancel={(e) => {
        e.preventDefault()
        close()
      }}
      onClick={(e) => {
        if (e.target === ref.current) close()
      }}
    >
      <div className="modal">
        <header>
          {header ?? <h2>{title}</h2>}
          <IconButton label={t('Закрыть', 'Close')} onClick={close}>
            <X />
          </IconButton>
        </header>
        {children}
      </div>
    </dialog>
  )
}
export function Mark({ testBuild = false }: { testBuild?: boolean }) {
  if (testBuild)
    return (
      <svg className="brand" width="26" height="26" viewBox="2 2 28 28" aria-hidden="true">
        <image href="../icon-test-256.png" width="32" height="32" />
      </svg>
    )
  return (
    <svg className="brand" width="26" height="26" viewBox="0 0 32 32" fill="none" aria-hidden="true">
      <rect width="32" height="32" rx="10" fill="currentColor" />
      <path d={mark.path} fill="white" />
    </svg>
  )
}
export function Wave({ level, large = false }: { level?: number; large?: boolean }) {
  const bars = large ? 35 : 17
  return (
    <span aria-hidden className={'wave ' + (large ? 'large' : '')}>
      {Array.from({ length: bars }, (_, index) => {
        const x = index / (bars - 1),
          envelope = Math.exp(-((x - 0.48) ** 2) * 12)
        const f =
          0.07 +
          envelope * (0.1 + 0.36 * Math.sin(index * 1.83) ** 2 + 0.49 * Math.cos(index * 0.33) ** 2)
        return (
          <i
            key={index}
            style={{
              height: large ? Math.max(3, Math.round(31 * f)) : 25,
              transform: large
                ? undefined
                : 'scaleY(' + Math.max(0.09, f * (level === undefined ? 1 : level + 0.14)) + ')',
            }}
          />
        )
      })}
    </span>
  )
}
export function KindIcon({ entry, focusImport = true }: { entry: Entry; focusImport?: boolean }) {
  const kind = entryKind(entry)
  const I = icons[kind]
  const hint = importHint(entry)
  return (
    <span className={'kind ' + kind}>
      <I size={15} />
      {kind === 'summary' ? summaryLabel(entry) : singular[kind]}
      {hint && (
        <span
          className="import-origin"
          data-incomplete={entry.incompleteAudio || undefined}
          data-hint={hint}
          tabIndex={focusImport ? 0 : undefined}
          aria-description={hint}
        >
          <FileUp size={12} aria-hidden="true" />
          {t('Импортировано', 'Imported')}
        </span>
      )}
    </span>
  )
}
