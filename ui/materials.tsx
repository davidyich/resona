import { useState, useRef, useEffect } from 'react'
import { ArrowUpRight, Download, FileText, Pencil } from 'lucide-react'
import type { Entry, RecordingFile, Topic } from '../desktop/domain'
import { isMarkdownFile } from '../desktop/materials'
import { t } from '../desktop/i18n'
import { call, Modal } from './common'
import { NoteEditor } from './note-editor'
import './materials.css'

// A long object timeline must not decrypt all images at once.
export function FileThumbnail({ entryId, file }: { entryId: string; file: RecordingFile }) {
  const box = useRef<HTMLSpanElement>(null)
  const [image, show] = useState<string>()
  useEffect(() => {
    show(undefined)
    if (!file.mime.startsWith('image/')) return
    let disposed = false
    let generation = 0
    const observer = new IntersectionObserver(
      (items) => {
        const visible = items.some((item) => item.isIntersecting)
        const current = ++generation
        if (!visible) {
          show(undefined)
          return
        }
        if (file.preview) {
          show(file.preview)
          return
        }
        void call<string>({ op: 'attachmentPreview', id: entryId, fileId: file.id }, () => {}).then(
          (value) => {
            if (!disposed && generation === current) show(value)
          },
        )
      },
      { rootMargin: '120px' },
    )
    observer.observe(box.current!)
    return () => {
      disposed = true
      observer.disconnect()
    }
  }, [entryId, file.id, file.mime, file.preview])
  return (
    <span className="file-thumb" ref={box} aria-hidden>
      {image ? <img src={image} alt="" onError={() => show(undefined)} /> : <FileText size={18} />}
    </span>
  )
}

export function MaterialAction({
  topic,
  entryId,
  entries,
  openEntry,
  openObject,
}: {
  topic: Topic
  entryId: string
  entries: Entry[]
  openEntry?: (id: string) => void
  openObject?: (entryId: string, topicId: string) => void
}) {
  const [error, warn] = useState('')
  const [busy, setBusy] = useState(false)
  const [editing, setEditing] = useState(false)
  const file = topic.file
  return (
    <>
      <div className="material-action">
        {file && <FileThumbnail file={file} entryId={entryId} />}
        <span>
          {file ? file.name : topic.url}
          {file && (
            <small>
              {file.size < 1048576
                ? Math.ceil(file.size / 1024) + t(' КБ', ' KB')
                : (file.size / 1048576).toFixed(1) + t(' МБ', ' MB')}
            </small>
          )}
        </span>
        {file && isMarkdownFile(file) && (
          <button type="button" className="secondary" onClick={() => setEditing(true)}>
            <Pencil size={15} aria-hidden />
            {t('Открыть', 'Open')}
          </button>
        )}
        <button
          type="button"
          className="secondary"
          disabled={busy}
          onClick={async () => {
            warn('')
            setBusy(true)
            await call(
              file
                ? { op: 'exportAttachment', id: entryId, fileId: file.id }
                : { op: 'openLink', id: entryId, topicId: topic.id },
              warn,
            )
            setBusy(false)
          }}
        >
          {file ? <Download size={15} /> : <ArrowUpRight size={15} />}
          {file ? t('Сохранить как…', 'Save as…') : t('Открыть', 'Open')}
        </button>
      </div>
      {error && <p role="alert">{error}</p>}
      {editing && file && (
        <MarkdownAttachment
          key={file.id}
          file={file}
          id={entryId}
          entries={entries}
          close={() => setEditing(false)}
          openEntry={openEntry}
          openObject={openObject}
        />
      )}
    </>
  )
}

function MarkdownAttachment({
  file,
  id,
  entries,
  close,
  openEntry,
  openObject,
}: {
  file: RecordingFile
  id: string
  entries: Entry[]
  close: () => void
  openEntry?: (id: string) => void
  openObject?: (entryId: string, topicId: string) => void
}) {
  const [original, setOriginal] = useState<{ text: string; revision: number; editable: boolean }>()
  const [text, setText] = useState('')
  const [preview, setPreview] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const dirty = original && original.text !== text
  useEffect(() => {
    let active = true
    void call<NonNullable<typeof original>>(
      { op: 'readMarkdownAttachment', id, fileId: file.id },
      (error) => {
        if (active) setError(error)
      },
    ).then((value) => {
      if (!active || !value) return
      const text = value.text.replace(/^\ufeff/, '')
      setOriginal({ ...value, text })
      setText(text)
    })
    return () => {
      active = false
    }
  }, [id, file.id])
  return (
    <Modal
      title={file.name}
      close={() => {
        if (!dirty && !busy) close()
      }}
    >
      <div className="markdown-attachment">
        {original && (
          <NoteEditor
            editing={original.editable && !preview}
            value={text}
            entryId={id}
            entries={entries}
            openEntry={!dirty ? openEntry : undefined}
            openObject={!dirty ? openObject : undefined}
            label={t('Текст Markdown-файла', 'Markdown file text')}
            disabled={busy}
            onChange={setText}
          />
        )}
        {error && <p role="alert">{error}</p>}
        {!original && !error && <p role="status">{t('Открываем файл…', 'Opening file…')}</p>}
        <div className="actions">
          {original?.editable && (
            <button
              type="button"
              className="secondary"
              disabled={busy}
              onClick={() => setPreview(!preview)}
            >
              {preview ? t('Редактировать', 'Edit') : t('Просмотр', 'Preview')}
            </button>
          )}
          <button type="button" className="secondary" disabled={busy} onClick={close}>
            {dirty ? t('Отменить правки', 'Discard changes') : t('Закрыть', 'Close')}
          </button>
          {original?.editable && (
            <button
              type="button"
              className="primary"
              disabled={!dirty || busy}
              onClick={async () => {
                setBusy(true)
                setError('')
                const saved = await call<boolean>(
                  {
                    op: 'saveMarkdownAttachment',
                    id,
                    fileId: file.id,
                    revision: original.revision,
                    text,
                  },
                  setError,
                )
                if (saved) close()
                else setBusy(false)
              }}
            >
              {t('Сохранить', 'Save')}
            </button>
          )}
        </div>
      </div>
    </Modal>
  )
}
