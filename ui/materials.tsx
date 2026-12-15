import { useState, useRef, useEffect } from 'react'
import { ArrowUpRight, Download, FileText } from 'lucide-react'
import type { RecordingFile, Topic } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { call } from './common'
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

export function MaterialAction({ topic, entryId }: { topic: Topic; entryId: string }) {
  const [error, warn] = useState('')
  const [busy, setBusy] = useState(false)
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
    </>
  )
}
