import { useState } from 'react'
import { FileText } from 'lucide-react'
import type { AssistantDocument } from '../desktop/assistant-document'
import type { Entry } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { call, Modal } from './common'
import { NoteMarkdown } from './note-markdown'

export function AssistantDocumentReview({
  document,
  close,
  saved,
}: {
  readonly document: AssistantDocument
  readonly close: () => void
  readonly saved: (entry: Entry) => void
}) {
  const [name, rename] = useState(document.name)
  const [busy, wait] = useState(false)
  const [error, fail] = useState('')
  return (
    <Modal title={t('Создать Markdown-файл', 'Create Markdown file')} close={close}>
      <div className="assistant-document-review">
        <label>
          {t('Имя файла', 'Filename')}
          <input
            aria-label={t('Имя файла', 'Filename')}
            value={name}
            onChange={(event) => rename(event.target.value)}
            disabled={busy}
          />
        </label>
        <div className="assistant-document-content">
          <NoteMarkdown value={document.content} />
        </div>
        <p className="hint">
          {t(
            'Файл появится в библиотеке. Его можно открыть, отредактировать и сохранить на устройство.',
            'The file will appear in your library. You can open, edit and export it.',
          )}
        </p>
        {error && (
          <p className="failed" role="alert">
            {error}
          </p>
        )}
        <div className="actions">
          <button className="secondary" disabled={busy} onClick={close}>
            {t('Отмена', 'Cancel')}
          </button>
          <button
            className="primary"
            disabled={busy || !name.trim()}
            onClick={async () => {
              wait(true)
              const result = await call<Entry>(
                { op: 'createAssistantDocument', document: { ...document, name } },
                fail,
              )
              wait(false)
              if (result) {
                saved(result)
                close()
              }
            }}
          >
            <FileText size={15} />
            {busy ? t('Создаю…', 'Creating…') : t('Создать файл', 'Create file')}
          </button>
        </div>
      </div>
    </Modal>
  )
}
