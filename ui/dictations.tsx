import { Spinner } from './spinner'
import { useRef, useState } from 'react'
import { ArrowUpRight, Check, Copy, Mic, Pause, Pencil, Play, RotateCcw, Trash2 } from 'lucide-react'
import { dictationText, type Entry, type Snapshot } from '../desktop/domain'
import { t, translateMessage } from '../desktop/i18n'
import { shortcutLabel } from './shortcut'
import { busy, call, date, IconButton, Modal, stamp, time, toast, useAudioPlayer } from './common'
import { Range } from './controls'
import './dictations.css'

function Copyable({ text, compact = false }: { text: string; compact?: boolean }) {
  const [copied, setCopied] = useState(false)
  return (
    <button
      className={'dictation-copy ' + (compact ? 'compact' : '')}
      disabled={!text}
      aria-label={t('Копировать текст диктовки', 'Copy dictation text')}
      data-hint={t('Нажмите, чтобы скопировать', 'Click to copy')}
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(text)
          setCopied(true)
          toast(t('Текст скопирован', 'Text copied'))
        } catch {
          toast(t('Буфер обмена недоступен', 'Clipboard unavailable'))
        }
      }}
      onBlur={() => setCopied(false)}
      onMouseLeave={() => setCopied(false)}
    >
      <span className="dictation-words">{text}</span>
      <span className="dictation-copy-icon" aria-hidden="true">
        {copied ? <Check size={15} /> : <Copy size={15} />}
      </span>
    </button>
  )
}

function Audio({ e, compact = false }: { e: Entry; compact?: boolean }) {
  const audio = useAudioPlayer(e.id)
  const queued = useRef<number | null>(null)
  const [playing, setPlaying] = useState(false)
  const [position, setPosition] = useState(0)
  const [error, setError] = useState(false)
  return (
    <div className={'dictation-audio ' + (compact ? 'compact' : '')}>
      <audio
        ref={audio}
        preload="none"
        src={'resona-audio://' + e.id + '/mix'}
        onLoadedMetadata={(event) => {
          if (queued.current !== null) {
            event.currentTarget.currentTime = queued.current / 1000
            queued.current = null
          }
        }}
        onPlaying={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onEnded={() => setPlaying(false)}
        onTimeUpdate={(event) => setPosition(event.currentTarget.currentTime * 1000)}
        onError={() => {
          setError(true)
          setPlaying(false)
        }}
      />
      <IconButton
        label={playing ? t('Пауза', 'Pause') : t('Воспроизвести', 'Play')}
        onClick={() => {
          const player = audio.current
          if (!player) return
          if (playing) player.pause()
          else {
            setError(false)
            void player.play().catch(() => setError(true))
          }
        }}
      >
        {playing ? <Pause size={16} /> : <Play size={16} />}
      </IconButton>
      {!compact && (
        <Range
          aria-label={t('Позиция воспроизведения', 'Playback position')}
          min={0}
          max={Math.max(e.duration, 1)}
          step={100}
          value={position}
          onChange={(event) => {
            const at = Number(event.target.value)
            setPosition(at)
            if (audio.current && audio.current.readyState >= 1) audio.current.currentTime = at / 1000
            else {
              queued.current = at
              audio.current?.load()
            }
          }}
        />
      )}
      <span className="dictation-time">
        {playing || position > 0 ? time(position) + ' / ' : ''}
        {time(e.duration)}
      </span>
      {error && (
        <span className="dictation-error" role="status">
          {t('Не удалось воспроизвести', 'Playback failed')}
        </span>
      )}
    </div>
  )
}

function Status({ e, s }: { e: Entry; s: Snapshot }) {
  if (busy(e) || s.queue.includes(e.id))
    return (
      <span className="dictation-status" role="status">
        <Spinner size={13} />
        {t('Расшифровываем…', 'Transcribing…')}
      </span>
    )
  if (e.status === 'failed')
    return (
      <span className="dictation-error">{t('Не удалось расшифровать', 'Transcription failed')}</span>
    )
  if (!dictationText(e.segments))
    return <span className="dictation-status">{t('Пока без текста', 'No text yet')}</span>
  return null
}

export function DictationList({ s, open }: { s: Snapshot; open: (id: string) => void }) {
  const entries = s.entries
    .filter((e) => e.kind === 'dictation' && !e.deleted)
    .sort((a, b) => b.createdAt - a.createdAt)
  if (!entries.length)
    return (
      <div className="dictation-empty">
        <Mic size={24} />
        <p>{t('Здесь появятся ваши диктовки', 'Your dictations will appear here')}</p>
        <p>
          {s.mac ? t('Удерживайте ', 'Hold ') : t('Нажмите ', 'Press ')}
          <kbd>{shortcutLabel(s.prefs.hotkey, s.mac)}</kbd>
          {s.mac
            ? t(' в поле ввода и говорите.', ' in a text field and speak.')
            : t(
                ' в поле ввода, говорите и нажмите снова для завершения.',
                ' in a text field, speak, then press again to finish.',
              )}
        </p>
      </div>
    )
  return (
    <div className="dictation-list">
      {entries.map((e) => (
        <article className="dictation-row" key={e.id}>
          <div className="dictation-row-meta">
            <time dateTime={new Date(e.createdAt).toISOString()}>
              {date(e.createdAt)} · {stamp(e.createdAt)}
            </time>
            <Status e={e} s={s} />
          </div>
          {dictationText(e.segments) && <Copyable text={dictationText(e.segments)} compact />}
          <div className="dictation-row-actions">
            {s.media.includes(e.id) && e.duration > 0 ? (
              <Audio e={e} compact />
            ) : (
              <span className="dictation-status">{time(e.duration)}</span>
            )}
            <button className="dictation-open" onClick={() => open(e.id)}>
              {t('Посмотреть', 'View')}
              <ArrowUpRight size={14} />
            </button>
          </div>
        </article>
      ))}
    </div>
  )
}

export function DictationDetail({ s, e, back }: { s: Snapshot; e: Entry; back: () => void }) {
  const [dialog, setDialog] = useState<'edit' | 'retry' | 'delete'>()
  const [draft, setDraft] = useState('')
  const [revision, setRevision] = useState(e.updatedAt)
  const [working, setWorking] = useState(false)
  const locked = busy(e) || s.queue.includes(e.id) || s.analyzing.includes(e.id)
  const text = dictationText(e.segments)
  const hasAudio = s.media.includes(e.id) && e.duration > 0
  async function save() {
    setWorking(true)
    const words = draft.trim().split(/\s+/)
    let offset = 0
    const segments = e.segments.length
      ? e.segments.map((segment, i) => {
          const count =
            i === e.segments.length - 1
              ? words.length - offset
              : (segment.text.trim().match(/\S+/g)?.length ?? 0)
          const text = words.slice(offset, offset + count).join(' ')
          offset += count
          return { ...segment, text }
        })
      : [{ channel: 'mic' as const, start: 0, end: e.duration, text: words.join(' ') }]
    const saved = await call<Entry>({ op: 'save', id: e.id, revision, patch: { segments } })
    setWorking(false)
    if (saved) setDialog(undefined)
  }
  async function remove() {
    setWorking(true)
    try {
      await window.resona.invoke({ op: 'delete', id: e.id, revision: e.updatedAt })
      back()
    } catch (error) {
      toast(translateMessage(error instanceof Error ? error.message : String(error)))
    } finally {
      setWorking(false)
    }
  }
  return (
    <div className="dictation-detail">
      <header className="dictation-detail-header">
        <h1>{t('Диктовка', 'Dictation')}</h1>
        <time dateTime={new Date(e.createdAt).toISOString()}>
          {date(e.createdAt)} · {stamp(e.createdAt)}
        </time>
      </header>
      {hasAudio && <Audio e={e} />}
      {!hasAudio && e.tracks.length > 0 && (
        <p className="dictation-status">
          {t('Аудио недоступно на этом устройстве', 'Audio is unavailable on this device')}
        </p>
      )}
      <Status e={e} s={s} />
      {e.message && (
        <p className="dictation-error" role="status">
          {translateMessage(e.message)}
        </p>
      )}
      {text && <Copyable text={text} />}
      {e.originalDictation && e.originalDictation !== text && (
        <details>
          <summary>{t('Исходная расшифровка', 'Original transcription')}</summary>
          <Copyable text={e.originalDictation} />
        </details>
      )}
      <div className="dictation-detail-actions">
        <button
          disabled={locked}
          onClick={() => {
            setDraft(text)
            setRevision(e.updatedAt)
            setDialog('edit')
          }}
        >
          <Pencil size={15} />
          {t('Исправить текст', 'Edit text')}
        </button>
        <button disabled={locked || !hasAudio} onClick={() => setDialog('retry')}>
          <RotateCcw size={15} />
          {t('Повторить расшифровку', 'Transcribe again')}
        </button>
        <IconButton
          className="dictation-delete"
          label={t('Удалить диктовку', 'Delete dictation')}
          disabled={locked}
          onClick={() => setDialog('delete')}
        >
          <Trash2 size={16} />
        </IconButton>
      </div>
      {dialog === 'edit' && (
        <Modal
          title={t('Исправить текст', 'Edit text')}
          close={() => {
            if (!working) setDialog(undefined)
          }}
        >
          <form
            className="dictation-edit"
            onSubmit={(event) => {
              event.preventDefault()
              void save()
            }}
          >
            <textarea
              autoFocus
              aria-label={t('Текст диктовки', 'Dictation text')}
              rows={8}
              value={draft}
              onChange={(event) => setDraft(event.target.value)}
              disabled={working}
            />
            <div className="actions">
              <button
                type="button"
                className="secondary"
                disabled={working}
                onClick={() => setDialog(undefined)}
              >
                {t('Отмена', 'Cancel')}
              </button>
              <button className="primary" disabled={working || locked || !draft.trim()}>
                {working ? t('Сохраняем…', 'Saving…') : t('Сохранить', 'Save')}
              </button>
            </div>
          </form>
        </Modal>
      )}
      {dialog === 'retry' && (
        <Modal
          title={t('Повторить расшифровку?', 'Transcribe again?')}
          close={() => setDialog(undefined)}
        >
          <p>
            {t(
              'Текущий текст будет заменён новой расшифровкой. Аудио сохранится.',
              'The current text will be replaced by a new transcription. Audio will be kept.',
            )}
          </p>
          <div className="actions">
            <button className="secondary" onClick={() => setDialog(undefined)}>
              {t('Отмена', 'Cancel')}
            </button>
            <button
              className="primary"
              disabled={locked || !hasAudio}
              onClick={() => {
                void call({ op: 'transcribe', id: e.id })
                setDialog(undefined)
              }}
            >
              {t('Расшифровать', 'Transcribe')}
            </button>
          </div>
        </Modal>
      )}
      {dialog === 'delete' && (
        <Modal
          title={t('Удалить диктовку?', 'Delete dictation?')}
          close={() => {
            if (!working) setDialog(undefined)
          }}
        >
          <p>
            {t(
              'Текст и аудио этой диктовки будут удалены.',
              'This dictation’s text and audio will be deleted.',
            )}
          </p>
          <div className="actions">
            <button className="secondary" disabled={working} onClick={() => setDialog(undefined)}>
              {t('Отмена', 'Cancel')}
            </button>
            <button
              className="primary danger"
              disabled={working || locked}
              onClick={() => void remove()}
            >
              {t('Удалить', 'Delete')}
            </button>
          </div>
        </Modal>
      )}
    </div>
  )
}
