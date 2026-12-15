import { TranscribeButton } from './transcribe-button'
import { Spinner } from './spinner'
import { useEffect, useState } from 'react'
import { createPortal } from 'react-dom'
import { Check, CircleAlert, Square, X } from 'lucide-react'
import type { Snapshot } from '../desktop/domain'
import { t, translateMessage } from '../desktop/i18n'
import { act, call, IconButton, Modal, modelNames } from './common'
import './import-queue.css'

export function ImportQueueBar({ s, setup }: { s: Snapshot; setup: () => void }) {
  const batch = s.imports
  const [details, showDetails] = useState(false)
  useEffect(() => {
    if (!batch?.failed) showDetails(false)
  }, [batch?.failed])
  if (!batch) return null
  const { phase, total, completed, pending, ready, failed, file, entryId, issues, retryable } = batch
  const last = issues.at(-1)
  const lastError = last && [last.file, translateMessage(last.message)].filter(Boolean).join(' · ')
  const ended = phase === 'stopped' || phase === 'complete'
  const percent = phase === 'transcribing' && entryId ? (s.progress[entryId] ?? 0) : undefined
  const title = {
    reading: t('Импорт', 'Importing'),
    waiting: t('В очереди', 'Queued'),
    transcribing: t('Расшифровка', 'Transcribing'),
    analyzing: t('Анализ', 'Analyzing'),
    stopping: t('Останавливаем…', 'Stopping…'),
    stopped: t('Остановлено', 'Stopped'),
    complete: t('Обработано', 'Processed'),
  }[phase]
  const detail = [
    ready && t('С текстом', 'Transcribed') + ' ' + ready,
    pending && t('Ждут расшифровки', 'Pending') + ' ' + pending,
    failed && t('Ошибок', 'Failed') + ' ' + failed,
  ]
    .filter(Boolean)
    .join(' · ')
  const summary = ready || pending ? detail : lastError || t('Файлы не добавлены', 'No files added')
  const position = ended ? completed : Math.min(completed + 1, total)
  const Icon = !ended ? Spinner : failed ? CircleAlert : phase === 'stopped' ? Square : Check
  return (
    <div className="import-queue">
      {failed && ended ? (
        <IconButton label={t('Ошибки импорта', 'Import errors')} onClick={() => showDetails(true)}>
          <CircleAlert />
        </IconButton>
      ) : (
        <Icon aria-hidden size={16} />
      )}
      {details &&
        ended &&
        failed > 0 &&
        createPortal(
          <Modal title={t('Ошибки импорта', 'Import errors')} close={() => showDetails(false)}>
            <ul className="import-issues">
              {issues.map(({ file, message }, index) => (
                <li key={index}>
                  <strong>{file}</strong>
                  <p className="hint">{translateMessage(message)}</p>
                </li>
              ))}
            </ul>
          </Modal>,
          document.body,
        )}
      <div role="status" className="import-summary">
        <strong>
          {title} {position} / {total}
          {percent != null && ' · ' + percent + '%'}
        </strong>
        <span
          data-hint={
            ended
              ? [detail, lastError].filter(Boolean).join(' · ')
              : [file, batch.model && modelNames[batch.model]].filter(Boolean).join(' · ')
          }
        >
          {ended ? summary : file}
        </span>
      </div>
      {ended ? (
        <>
          {(pending > 0 || retryable > 0) && (
            <TranscribeButton
              s={s}
              setup={setup}
              label={pending ? t('Расшифровать', 'Transcribe') : t('Повторить', 'Retry')}
              onRun={(model) => void call({ op: 'transcribeImports', model })}
            />
          )}
          <IconButton
            label={t('Скрыть итог импорта', 'Dismiss import summary')}
            onClick={act({ op: 'dismissImports' })}
          >
            <X />
          </IconButton>
        </>
      ) : (
        <button
          className="secondary"
          disabled={phase === 'stopping'}
          onClick={act({ op: 'stopImports' })}
          data-hint={t(
            'Остановить очередь. Готовые записи останутся в библиотеке.',
            'Stop the queue. Completed imports stay in the library.',
          )}
        >
          <Square size={11} fill="currentColor" /> {t('Остановить', 'Stop')}
        </button>
      )}
    </div>
  )
}
