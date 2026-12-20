import { Spinner } from './spinner'
import { t, locale } from '../desktop/i18n'
import {
  useState,
  useEffect,
  useLayoutEffect,
  useRef,
  useId,
  type ReactNode,
  type CSSProperties,
} from 'react'
import {
  Mic,
  MicOff,
  Square,
  Pause,
  Play,
  Maximize2,
  GripVertical,
  Check,
  Monitor,
  AudioWaveform,
  Pin,
  PinOff,
  Paperclip,
  X,
} from 'lucide-react'
import {
  maxRecordingFileBytes,
  maxRecordingFiles,
  maxRecordingNotes,
  type RecordingFile,
  type RecordingMention,
  type ReferenceEntry,
  type AudioInput,
  type Snapshot,
  type CaptureState,
  type SourceApp,
  type Entry,
} from '../desktop/domain'
import { IconButton, time, act, call, compact, icons, singular } from './common'
import { Segments, Select } from './controls'
import { NoteEditor } from './note-editor'
import { shortcutLabel } from './shortcut'
import './sources.css'
import './recording-workspace.css'
export function RecorderBar({ s, access }: { s: Snapshot; access: () => void }) {
  const [state, set] = useState<CaptureState | null>(s.active)
  async function stop() {
    await call({ op: 'stop' })
  }
  const activeEntry = s.entries.find((entry) => entry.id === state?.entryId)
  const { meetingsEnabled, voiceNotesEnabled } = s.prefs
  const choice = !meetingsEnabled ? 'note' : !voiceNotesEnabled ? 'meeting' : s.recordMode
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
        document.documentElement.dataset.glass !== 'true' &&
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
  }, [!!state?.quiet, !!activeEntry])
  const Type = icons[state?.kind ?? choice]
  const expand = compact && (
    <IconButton label={t('Развернуть приложение', 'Expand app')} onClick={act({ op: 'library' })}>
      <Maximize2 size={16} />
    </IconButton>
  )
  const windowTools = compact && (
    <div className="window-tools" role="group" aria-label={t('Управление окном', 'Window controls')}>
      {!state && <GripVertical className="grip" aria-hidden size={16} />}
      {expand}
      <IconButton
        label={
          s.prefs.pinned ? t('Открепить окно', 'Unpin window') : t('Поверх других окон', 'Keep on top')
        }
        aria-pressed={s.prefs.pinned}
        onClick={act({ op: 'settings', prefs: { pinned: !s.prefs.pinned } })}
      >
        {s.prefs.pinned ? <Pin size={15} fill="currentColor" /> : <PinOff size={15} />}
      </IconButton>
    </div>
  )
  const stopLabel = t('Остановить и сохранить', 'Stop and save')
  const stopHint = recordingHint(
    stopLabel,
    !s.permissions.shortcutsReserved && state?.kind === 'meeting' ? s.prefs.meetingKeys.stop : '',
    s.mac,
  )
  if (state && state.kind !== 'dictation' && activeEntry)
    return (
      <RecordingWorkspace
        key={activeEntry.id}
        entry={activeEntry}
        sample={state}
        s={s}
        stop={stop}
        stopHint={stopHint}
        windowTools={windowTools}
      />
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
        !s.permissions.shortcutsReserved && choice === 'meeting' ? s.prefs.meetingKeys.start : '',
        s.mac,
      )}
      onClick={start}
    >
      <span />
      {!compact && t('Записать', 'Record')}
    </button>
  )
  return (
    <>
      <div
        ref={box}
        className={
          'recorder ' +
          (compact ? 'floating' : 'dock') +
          (state ? ' live' : '') +
          (!s.prefs.voiceNotesEnabled && !state ? ' meeting-only' : '')
        }
      >
        <span className="surface" aria-hidden="true" />
        {state ? (
          <>
            <div className="current appear">
              {!compact && state.kind === 'dictation' && <Type />}
              <div>
                {!compact && state.kind !== 'dictation' && activeEntry ? (
                  <strong>{activeEntry.title}</strong>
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
            {compact && windowTools}
            {meetingsEnabled && voiceNotesEnabled ? (
              <Segments<Snapshot['recordMode']>
                label={t('Режим записи', 'Recording mode')}
                value={choice}
                options={[
                  { id: 'meeting', label: singular.meeting },
                  { id: 'note', label: singular.note },
                ]}
                onChange={(value) => void call({ op: 'recordMode', value })}
              />
            ) : null}
            {choice === 'meeting' ? (
              <AudioSources input={s.input} micId={s.prefs.micId} />
            ) : (
              <NoteMicrophone micId={s.prefs.micId} />
            )}
            {record}
          </>
        )}
        {state && windowTools}
      </div>
    </>
  )
}

function RecordingWorkspace({
  entry,
  sample,
  s,
  stop,
  stopHint,
  windowTools,
}: {
  entry: Entry
  sample: CaptureState
  s: Snapshot
  stop: () => Promise<void>
  stopHint: string
  windowTools: ReactNode
}) {
  const [title, setTitle] = useState(entry.titleSource === 'default' ? '' : entry.title)
  const [notes, setNotes] = useState(entry.recordingNotes ?? '')
  const [mentions, setMentions] = useState(entry.recordingMentions ?? [])
  const [references, setReferences] = useState<ReferenceEntry[]>()
  const [confirm, setConfirm] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [dragging, setDragging] = useState(false)
  const cancel = useRef<HTMLButtonElement>(null)
  const keep = useRef<HTMLButtonElement>(null)
  const depth = useRef(0)
  const confirmId = useId()
  // Electron restores focus to the previous input when its window is shown.
  // Accept the other window's draft even when that input still has focus.
  const pendingEdits = useRef(0)
  useEffect(() => {
    if (!compact) return
    let active = true
    function load() {
      if (document.hidden) return
      void call<ReferenceEntry[]>({ op: 'recordingReferences', id: entry.id }, setError).then(
        (entries) => {
          if (active) setReferences(entries ?? [])
        },
      )
    }
    load()
    document.addEventListener('visibilitychange', load)
    return () => {
      active = false
      document.removeEventListener('visibilitychange', load)
    }
  }, [entry.id])
  useLayoutEffect(() => {
    if (pendingEdits.current) return
    const incoming = entry.titleSource === 'default' ? '' : entry.title
    setTitle((current) => (current.trim().replace(/\s+/gu, ' ') === incoming ? current : incoming))
    setNotes(entry.recordingNotes ?? '')
    setMentions(entry.recordingMentions ?? [])
  }, [entry])
  useEffect(() => {
    if (confirm) keep.current?.focus()
  }, [confirm])
  const files = entry.objects
    .filter((object) => object.type === 'file' && object.file)
    .map((object) => object.file!)
  const Kind = icons[sample.kind]
  const attachLabel = busy ? t('Добавление…', 'Attaching…') : t('Прикрепить', 'Attach')
  const [fileView, setFileView] = useState<'closed' | 'open' | 'closing'>('closed')
  const allFiles = fileView === 'open'
  const moreFiles = useRef<HTMLButtonElement>(null)
  const filePanel = useRef<HTMLDivElement>(null)
  const filePanelId = useId()
  const [stripWidth, setStripWidth] = useState(compact ? 324 : 196)
  // Cards advance by 29 px. The corner button extends 5 px past the stack padding.
  const available = stripWidth - 71
  const capacity = Math.max(1, Math.floor(available / 29))
  const previewCount =
    files.length > capacity ? Math.max(1, Math.floor((available - 5) / 29)) : capacity
  const hiddenCount = Math.max(0, files.length - previewCount)
  const editor = useRef<HTMLDivElement>(null)
  const fileActions = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const node = fileActions.current
    const viewport = editor.current
    if (!node || !viewport) return
    const observer = new ResizeObserver((entries) => {
      const strip = entries.find((entry) => entry.target === node)?.borderBoxSize[0]
      if (strip) {
        viewport.style.setProperty('--attachment-height', strip.blockSize + 'px')
        if (strip.inlineSize) setStripWidth(strip.inlineSize)
      }
      // Chromium can retain the last scroll mask when a long draft is shortened.
      viewport.toggleAttribute('data-scrollable', viewport.scrollHeight > viewport.clientHeight)
    })
    observer.observe(node, { box: 'border-box' })
    observer.observe(viewport)
    for (const child of viewport.children) observer.observe(child)
    return () => observer.disconnect()
  }, [confirm])
  useLayoutEffect(() => {
    const panel = filePanel.current
    if (!panel) return
    if (allFiles) panel.focus({ preventScroll: true })
    const motion = animateFiles(panel, allFiles)
    if (!allFiles) {
      if (motion.length) motion[0].onfinish = () => setFileView('closed')
      else setFileView('closed')
    }
    return () => motion.forEach((animation) => animation.cancel())
  }, [fileView])
  useEffect(() => {
    if (!allFiles) return
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopImmediatePropagation()
      closeFiles()
    }
    const dismiss = (event: PointerEvent) => {
      if (
        !filePanel.current?.contains(event.target as Node) &&
        !cancel.current?.contains(event.target as Node) &&
        !moreFiles.current?.contains(event.target as Node)
      )
        setFileView('closing')
    }
    document.addEventListener('pointerdown', dismiss)
    document.addEventListener('keydown', escape, true)
    return () => {
      document.removeEventListener('pointerdown', dismiss)
      document.removeEventListener('keydown', escape, true)
    }
  }, [allFiles])
  useEffect(() => {
    if (allFiles && files.length <= previewCount) {
      setFileView('closed')
      fileActions.current?.querySelector<HTMLButtonElement>('.recording-attach')?.focus()
    }
  }, [allFiles, files.length, previewCount])
  function closeFiles() {
    setFileView('closing')
    moreFiles.current?.focus()
  }
  const closeLabel = allFiles
    ? t('Свернуть вложения', 'Collapse attachments')
    : t('Отменить запись', 'Discard recording')
  const stackSeed = previewSeed(entry.id)
  function renderFile(file: RecordingFile, index: number) {
    // Each pair leans both ways. The recording picks the order, the file the amount.
    const left = (stackSeed >>> Math.floor(index / 2)) & 1
    const tilt = (160 + (previewSeed(file.id, stackSeed) % 391)) / 100
    return (
      <RecordingAttachment
        key={file.id}
        file={file}
        angle={index % 2 === left ? -tilt : tilt}
        remove={() => void call({ op: 'removeAttachment', id: entry.id, fileId: file.id }, setError)}
      />
    )
  }
  async function attach(files: File[]) {
    if (!files.length || busy || confirm) return
    if (files.some((file) => file.size > maxRecordingFileBytes))
      return setError(t('До 32 МБ на файл.', 'Up to 32 MB per file.'))
    if (files.length + entry.objects.filter((o) => o.file).length > maxRecordingFiles)
      return setError(t('До 20 файлов на запись.', 'Up to 20 files per recording.'))
    setError('')
    setBusy(true)
    try {
      await window.resona.attachFiles(entry.id, files)
    } catch {
      setError(
        t('Не удалось прикрепить файлы. Попробуйте ещё раз.', 'Could not attach files. Try again.'),
      )
    } finally {
      setBusy(false)
    }
  }
  function draft(value: { title?: string; notes?: string; mentions?: RecordingMention[] }) {
    pendingEdits.current++
    void call({ op: 'recordingDraft', id: entry.id, ...value }, setError).finally(() => {
      pendingEdits.current--
    })
  }
  function closeConfirm() {
    setConfirm(false)
    requestAnimationFrame(() => cancel.current?.focus())
  }
  return (
    <div
      className={
        'recorder live recording-workspace ' +
        (compact ? 'floating' : 'dock') +
        (dragging ? ' is-dragging' : '')
      }
      onDragEnter={(event) => {
        event.preventDefault()
        event.stopPropagation()
        if (confirm) return
        depth.current++
        setDragging(true)
      }}
      onDragOver={(event) => {
        event.preventDefault()
        event.stopPropagation()
        event.dataTransfer.dropEffect = confirm ? 'none' : 'copy'
      }}
      onDragLeave={(event) => {
        event.preventDefault()
        event.stopPropagation()
        if (depth.current && --depth.current === 0) setDragging(false)
      }}
      onDropCapture={(event) => {
        event.preventDefault()
        event.stopPropagation()
        depth.current = 0
        setDragging(false)
        if (confirm) return
        const files = Array.from(event.dataTransfer.files)
        if (files.length) void attach(files)
        else {
          const text =
            event.dataTransfer.getData('text/uri-list') || event.dataTransfer.getData('text/plain')
          if (text) {
            const next = (notes + (notes ? '\n' : '') + text).slice(0, maxRecordingNotes)
            setNotes(next)
            draft({ notes: next, mentions })
          }
        }
      }}
      onPasteCapture={(event) => {
        if (confirm) return
        const files = Array.from(event.clipboardData.files)
        if (files.length) {
          event.preventDefault()
          event.stopPropagation()
          void attach(files)
        } else if (!(
          event.target instanceof HTMLInputElement ||
          event.target instanceof HTMLTextAreaElement ||
          (event.target instanceof HTMLElement && event.target.isContentEditable)
        )) {
          const text = event.clipboardData.getData('text/plain')
          if (text) {
            event.preventDefault()
            const next = (notes + (notes ? '\n' : '') + text).slice(0, maxRecordingNotes)
            setNotes(next)
            draft({ notes: next, mentions })
          }
        }
      }}
    >
      <span className="surface" aria-hidden="true" />
      <div className="recording-heading">
        <span className="recording-kind">
          <Kind size={16} aria-hidden />
          {sample.starting
            ? t('Подключение', 'Connecting')
            : sample.paused
              ? t('На паузе', 'Paused')
              : singular[sample.kind]}
        </span>
        {windowTools}
        {!confirm &&
          !allFiles &&
          !sample.starting &&
          s.activeInput &&
          (sample.kind === 'meeting' ? (
            <AudioSources
              recordingId={entry.id}
              input={s.activeInput.input}
              micId={s.activeInput.micId}
            />
          ) : (
            <NoteMicrophone recordingId={entry.id} micId={s.activeInput.micId} />
          ))}
        {!confirm && (
          <button
            type="button"
            ref={cancel}
            aria-label={closeLabel}
            data-hint={closeLabel}
            onClick={() => {
              if (allFiles) return closeFiles()
              setError('')
              depth.current = 0
              setDragging(false)
              setConfirm(true)
            }}
            className={allFiles ? 'icon recording-collapse' : 'icon recording-cancel'}
          >
            <X size={15} />
          </button>
        )}
      </div>
      <div className="recording-body">
        <div ref={editor} className="recording-editor" inert={allFiles}>
          {confirm ? (
            title && (
              <div className="recording-draft-title" title={title}>
                {title}
              </div>
            )
          ) : (
            <div className="recording-title-row">
              <textarea
                className="recording-draft-title"
                rows={1}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
                    event.preventDefault()
                    event.currentTarget
                      .closest('.recording-workspace')
                      ?.querySelector<HTMLElement>('.recording-notes')
                      ?.focus()
                  }
                }}
                aria-label={t('Название записи', 'Recording title')}
                placeholder={t('Название', 'Title')}
                maxLength={240}
                value={title}
                onChange={(event) => {
                  const value = event.target.value.replace(/[\n\r]+/gu, ' ')
                  setTitle(value)
                  draft({ title: value })
                }}
              />
            </div>
          )}
          <div
            className="recording-content"
            data-empty={!notes || undefined}
            hidden={confirm && (!compact || !notes)}
          >
            {(!compact || references || !mentions.length) && (
              <NoteEditor
                editing
                entryId={entry.id}
                entries={compact ? (references ?? []) : s.entries}
                disabled={confirm}
                recordingMentions={mentions}
                label={
                  dragging
                    ? t('Отпустите, чтобы добавить', 'Drop to attach')
                    : t('Замечания и ссылки…', 'Notes and links…')
                }
                value={notes}
                onChange={(notes, mentions = []) => {
                  setNotes(notes)
                  setMentions(mentions)
                  draft({ notes, mentions })
                }}
              />
            )}
          </div>
        </div>
        <div ref={fileActions} className="recording-attachment-actions" hidden={confirm}>
          {!!files.length && (
            <ul
              className="recording-attachments"
              inert={allFiles}
              aria-label={t('Вложения', 'Attachments')}
            >
              {files.slice(0, previewCount).map(renderFile)}
            </ul>
          )}
          {hiddenCount > 0 && (
            <button
              ref={moreFiles}
              type="button"
              className="recording-files-more"
              aria-label={t('Все вложения', 'All attachments') + ': ' + files.length}
              aria-expanded={allFiles}
              tabIndex={allFiles ? -1 : 0}
              aria-controls={filePanelId}
              aria-haspopup="dialog"
              onClick={() => (allFiles ? closeFiles() : setFileView('open'))}
            >
              <span data-wide={hiddenCount >= 10}>+{hiddenCount}</span>
            </button>
          )}
          <IconButton
            className="recording-attach"
            label={attachLabel}
            disabled={allFiles || busy || files.length >= maxRecordingFiles}
            onClick={async () => {
              setBusy(true)
              try {
                await call({ op: 'pickAttachments', id: entry.id }, setError)
              } finally {
                setBusy(false)
              }
            }}
          >
            {busy ? <Spinner /> : <Paperclip size={17} />}
          </IconButton>
        </div>
        {fileView !== 'closed' && (
          <div
            ref={filePanel}
            id={filePanelId}
            className="recording-files-panel"
            role="dialog"
            tabIndex={-1}
            inert={!allFiles}
            aria-label={t('Все вложения', 'All attachments')}
          >
            <ul>{files.map(renderFile)}</ul>
          </div>
        )}
      </div>
      {error && (
        <p className="recording-error" role="alert">
          <span>{error}</span>
          <IconButton label={t('Закрыть', 'Close')} onClick={() => setError('')}>
            <X size={14} />
          </IconButton>
        </p>
      )}
      {sample.quiet && !confirm && !error && (
        <div className="recording-quiet" role="alert">
          <span>{t(`Нет звука ${sample.quiet} мин`, `No audio for ${sample.quiet} min`)}</span>
          <button type="button" onClick={act({ op: 'keep' })}>
            {t('Продолжать', 'Continue')}
          </button>
        </div>
      )}
      {confirm ? (
        <div
          className="recording-discard"
          role="alertdialog"
          aria-labelledby={confirmId}
          aria-describedby={confirmId + '-description'}
          onKeyDown={(event) => {
            if (event.key === 'Escape') {
              event.preventDefault()
              event.stopPropagation()
              closeConfirm()
            }
          }}
        >
          <strong id={confirmId}>{t('Удалить запись?', 'Discard recording?')}</strong>
          <p id={confirmId + '-description'}>
            {t(
              'Запись и вложения будут удалены без расшифровки и анализа.',
              'The recording and attachments will be deleted without transcription or analysis.',
            )}
          </p>
          <div>
            <button
              type="button"
              ref={keep}
              className="secondary"
              disabled={busy}
              onClick={closeConfirm}
            >
              {t('Оставить', 'Keep')}
            </button>
            <button
              type="button"
              className="primary danger recording-discard-confirm"
              disabled={busy}
              onClick={async () => {
                setBusy(true)
                await call({ op: 'discardRecording', id: entry.id }, setError)
                setBusy(false)
              }}
            >
              {t('Удалить', 'Discard')}
            </button>
          </div>
        </div>
      ) : (
        <div className="recording-footer">
          <time>{time(sample.elapsed)}</time>
          <span className="meters">
            {sample.kind === 'meeting' && (
              <RecordingWave system sample={sample} level={sample.system} />
            )}
            {(sample.kind !== 'meeting' || sample.hasMic) && (
              <RecordingWave sample={sample} level={sample.mic} />
            )}
          </span>
          <IconButton
            label={sample.paused ? t('Продолжить', 'Resume') : t('Пауза', 'Pause')}
            disabled={sample.starting}
            onClick={act({ op: 'pause' })}
          >
            {sample.paused ? <Play fill="currentColor" /> : <Pause fill="currentColor" />}
          </IconButton>
          <IconButton
            className="stop"
            label={t('Остановить и сохранить', 'Stop and save')}
            title={stopHint}
            disabled={busy}
            onClick={() => void stop()}
          >
            <Square fill="currentColor" size={15} />
          </IconButton>
        </div>
      )}
    </div>
  )
}

// Measure once per toggle. The first cards travel from their actual stack positions,
// the remaining ones unfold from the counter. Only animate the visible grid rows.
function animateFiles(panel: HTMLElement, opening: boolean) {
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) return []
  const strip = panel.parentElement!
  const origins = Array.from(
    strip.querySelectorAll('.recording-attachments li, .recording-files-more'),
    (node) => node.getBoundingClientRect(),
  )
  const bounds = panel.getBoundingClientRect()
  const cards = Array.from(panel.querySelectorAll('.recording-preview'), (node, i) => ({
    node,
    box: node.getBoundingClientRect(),
    from: origins[Math.min(i, origins.length - 1)],
  }))
  const easing = 'cubic-bezier(.22,.8,.26,1)'
  const motion = [
    panel.animate(
      opening ? [{ opacity: 0 }, { opacity: 1 }] : [{ opacity: 1, offset: 0.3 }, { opacity: 0 }],
      {
        duration: opening ? 130 : 170,
        fill: 'both',
      },
    ),
  ]
  let delay = 0
  for (const { node, box, from } of cards) {
    if (!from || box.top >= bounds.bottom || box.bottom <= bounds.top) continue
    const x = from.x - box.x + (from.width - box.width) / 2
    // The +N badge overhangs the bottom of the strip. Its centre would put
    // the translated preview outside the grid and briefly create a scrollbar.
    const y = Math.min(from.y - box.y + (from.height - box.height) / 2, bounds.bottom - box.bottom - 1)
    const stack = { transform: `translate(${x}px, ${y}px) scale(.86)` }
    const grid = { transform: 'none' }
    motion.push(
      node.animate(opening ? [stack, grid] : [grid, stack], {
        duration: opening ? 230 : 170,
        easing: opening ? easing : 'cubic-bezier(.4,0,.7,1)',
        delay: opening ? delay : 0,
        fill: 'backwards',
      }),
    )
    delay = Math.min(64, delay + 8)
  }
  return motion
}

// Stable across audio updates and across the compact and sidebar recorders.
function previewSeed(value: string, seed = 0x811c9dc5) {
  for (let i = 0; i < value.length; i++) seed = Math.imul(seed ^ value.charCodeAt(i), 0x01000193)
  return (seed ^ (seed >>> 16)) >>> 0
}

function RecordingAttachment({
  file,
  angle,
  remove,
}: {
  file: RecordingFile
  angle: number
  remove: () => void
}) {
  const [failed, setFailed] = useState(false)
  const extension =
    file.name
      .match(/\.([^.]+)$/u)?.[1]
      .toUpperCase()
      .slice(0, 7) || t('ФАЙЛ', 'FILE')
  return (
    <li style={{ '--attachment-angle': `${angle}deg` } as CSSProperties}>
      <span
        className="recording-preview"
        tabIndex={0}
        role="img"
        aria-label={file.name}
        data-hint={file.name}
      >
        {file.preview && file.mime.startsWith('image/') && !failed ? (
          <img src={file.preview} alt="" onError={() => setFailed(true)} />
        ) : (
          <span className="recording-file-format">{extension}</span>
        )}
      </span>
      <button
        type="button"
        className="recording-file-remove"
        aria-label={t('Удалить вложение', 'Remove attachment') + ': ' + file.name}
        title={t('Удалить вложение', 'Remove attachment') + ': ' + file.name}
        onClick={remove}
      >
        <X size={12} />
      </button>
      <span className="recording-file-name">{file.name}</span>
    </li>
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
  const track = useRef<HTMLSpanElement>(null)
  const barCount = useRef(22)
  const [history, setHistory] = useState(() => Array<number>(22).fill(0))
  useLayoutEffect(() => {
    const node = track.current
    if (!node) return
    const observer = new ResizeObserver(() => {
      const count = Math.max(1, Math.floor((node.clientWidth + 2) / 4))
      barCount.current = count
      setHistory((previous) =>
        previous.length === count
          ? previous
          : [...Array<number>(Math.max(0, count - previous.length)).fill(0), ...previous].slice(-count),
      )
    })
    observer.observe(node)
    return () => observer.disconnect()
  }, [])
  useEffect(() => {
    if (document.hidden || sample.paused || sample.starting) return
    const normalized = Math.min(1, Math.max(0, Number.isFinite(level) ? level : 0))
    const amplitude = normalized <= 0.003 ? 0 : Math.min(1, Math.sqrt(normalized) * 1.65)
    setHistory((previous) => [...previous, amplitude].slice(-barCount.current))
  }, [sample, level])
  const floor = sample.kind === 'dictation' ? 0.09 : 0.2
  return (
    <span
      ref={track}
      aria-hidden
      className="wave recording-wave"
      data-channel={system ? 'system' : 'mic'}
    >
      {history.map((amplitude, index) => (
        <i key={index} style={{ transform: `scaleY(${floor + amplitude * (1 - floor)})` }} />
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
  const [mounted, setMounted] = useState(false)
  const [contentKey, setContentKey] = useState(0)
  const closing = useRef<AbortController | null>(null)
  function close() {
    setOpen(false)
    trigger.current?.focus({ preventScroll: true })
  }

  useLayoutEffect(() => {
    if (!open) return
    const popup = panel.current!
    const dock = trigger.current!.closest('.recorder')!
    const live = dock.classList.contains('recording-workspace')
    const place = () => {
      const anchor = trigger.current!.getBoundingClientRect()
      const bounds = live ? anchor : dock.getBoundingClientRect()
      const below = live
        ? innerHeight - bounds.bottom > bounds.top
        : compact && document.documentElement.classList.contains('open-below')
      const inset = live && compact ? 19 : 9
      const left = Math.max(inset, Math.min(anchor.left, innerWidth - popup.offsetWidth - inset))
      popup.style.left = left + 'px'
      popup.style.setProperty('--menu-anchor', anchor.left + anchor.width / 2 - left + 'px')
      popup.style.top = below ? bounds.bottom + 5 + 'px' : 'auto'
      popup.style.bottom = below ? 'auto' : innerHeight - bounds.top + 5 + 'px'
      const space = Math.max(0, (below ? innerHeight - bounds.bottom : bounds.top) - inset - 5)
      popup.style.maxHeight = space + 'px'
    }
    const hide = () => {
      if (document.hidden) setOpen(false)
    }
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || popup.querySelector('.rs-popover:popover-open')) return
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
      // Preserve the closing top layer and its native window for exactly as
      // long as it remains visible. Reopening reverses the active transition.
      const exit = (closing.current = new AbortController())
      const animations = popup
        .getAnimations()
        .filter((animation) => animation instanceof CSSTransition)
        .map((animation) => animation.finished)
      void Promise.allSettled(animations).then(() => {
        if (exit.signal.aborted) return
        closing.current = null
        setMounted(false)
        if (compact && !live && !document.querySelector('.audio-sources:popover-open')) {
          void call({ op: 'expand', active: false }).then(() => {
            if (!document.querySelector('.audio-sources:popover-open')) {
              document.documentElement.classList.remove('open-below')
              document.documentElement.style.removeProperty('--source-shift')
            }
          })
        }
      })
    }
  }, [open])

  async function toggle() {
    if (open) {
      close()
      return
    }
    closing.current?.abort()
    closing.current = null
    if (compact && !trigger.current?.closest('.recording-workspace')) {
      if (expanding.current) return
      expanding.current = true
      // Anchor the bar before the first frame with the larger native bounds.
      const placement = await call<{ below: boolean; shift: number }>({ op: 'sourcePlacement' })
      if (!placement || !trigger.current || document.hidden) {
        expanding.current = false
        return
      }
      const root = document.documentElement
      root.classList.toggle('open-below', placement.below)
      root.style.setProperty('--source-shift', placement.shift + 'px')
      const expanded = await call<boolean>({ op: 'expand', active: true })
      expanding.current = false
      if (!expanded || !trigger.current || document.hidden) {
        root.classList.remove('open-below')
        root.style.removeProperty('--source-shift')
        void call({ op: 'expand', active: false })
        return
      }
    }
    setContentKey((key) => key + 1)
    setMounted(true)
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
        {mounted && (
          <div className="audio-sources-content" key={contentKey}>
            {children(close, titleId)}
          </div>
        )}
      </div>
    </>
  )
}

// Grow only the scrollable list as devices arrive. The header and the
// microphone / Done row stay visible throughout the resize.
function SourceList({ children, labelledBy }: { children: ReactNode; labelledBy?: string }) {
  const list = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    if (!compact || !list.current) return
    const viewport = list.current
    const items = viewport.firstElementChild as HTMLElement
    const size = () => viewport.style.setProperty('--list-height', items.offsetHeight + 'px')
    const observer = new ResizeObserver(size)
    observer.observe(items)
    return () => observer.disconnect()
  }, [])
  return (
    <div
      ref={list}
      className="audio-sources-apps"
      role={labelledBy ? 'group' : undefined}
      aria-labelledby={labelledBy}
    >
      <div className="audio-source-items">{children}</div>
    </div>
  )
}

function AudioSources({
  input,
  micId,
  recordingId,
}: {
  input: AudioInput
  micId: string
  recordingId?: string
}) {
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
        <MeetingSources
          recordingId={recordingId}
          input={input}
          micId={micId}
          current={current}
          close={close}
          titleId={titleId}
        />
      )}
    </SourcePopover>
  )
}

function MeetingSources({
  recordingId,
  input,
  micId,
  current,
  close,
  titleId,
}: {
  recordingId?: string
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
      ...(recordingId ? { op: 'switchInput' as const, id: recordingId } : { op: 'input' as const }),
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
          disabled={saving}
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
        <SourceList labelledBy={titleId + '-apps'}>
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
                disabled={saving}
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
        </SourceList>
      </div>
      <div className="audio-sources-footer">
        <Select
          aria-label={micLabel}
          leadingIcon={
            microphone === '__none__' ? <MicOff size={15} aria-hidden /> : <Mic size={15} aria-hidden />
          }
          title={devices.find((device) => device.id === microphone)?.name}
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
        <button type="button" className="primary" disabled={saving} onClick={() => void apply()}>
          {t('Готово', 'Done')}
        </button>
      </div>
    </>
  )
}

function NoteMicrophone({ micId, recordingId }: { micId: string; recordingId?: string }) {
  return (
    <SourcePopover label={t('Выбрать микрофон', 'Choose microphone')} icon={<Mic size={17} />}>
      {(close, titleId) => (
        <MicrophoneOptions recordingId={recordingId} micId={micId} close={close} titleId={titleId} />
      )}
    </SourcePopover>
  )
}

function MicrophoneOptions({
  recordingId,
  micId,
  close,
  titleId,
}: {
  recordingId?: string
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
    const saved = await call<boolean>(
      recordingId
        ? { op: 'switchInput', id: recordingId, input: { mic: true, pid: 0, name: '' }, micId: id }
        : { op: 'settings', prefs: { micId: id } },
      () => {},
    )
    setSaving(false)
    if (saved) close()
    else setFailed(true)
  }

  const options = [{ id: '', name: t('Системный по умолчанию', 'System default') }, ...(devices ?? [])]
  const missing = micId && devices && !devices.some(({ id }) => id === micId)
  return (
    <>
      <h2 id={titleId}>{t('Выбрать микрофон', 'Choose microphone')}</h2>
      <SourceList>
        {options.map(({ id, name }) => (
          <button
            key={id}
            type="button"
            className="audio-source-option"
            aria-pressed={micId === id}
            data-hint={id ? name : undefined}
            disabled={saving}
            onClick={() => void select(id)}
          >
            <Mic size={15} aria-hidden />
            <span>{name}</span>
            {micId === id && <Check size={15} />}
          </button>
        ))}
        {missing && (
          <button type="button" className="audio-source-option" aria-pressed="true" disabled>
            <MicOff size={15} aria-hidden />
            <span>{t('Устройство недоступно', 'Device unavailable')}</span>
            <Check size={15} />
          </button>
        )}
        {(devices == null || failed) && (
          <p className="audio-sources-status" role="status">
            {failed
              ? t('Не удалось сохранить выбор', 'Could not save your selection')
              : devices === null
                ? t('Не удалось получить список', 'Could not load devices')
                : t('Загрузка…', 'Loading…')}
          </p>
        )}
      </SourceList>
    </>
  )
}
