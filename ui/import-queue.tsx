import { Check, CircleAlert, LoaderCircle, Square, X } from 'lucide-react'
import type { Snapshot } from '../desktop/domain'
import { t, translateMessage } from '../desktop/i18n'
import { act, IconButton } from './common'
import './import-queue.css'

export function ImportQueueBar({ s, setup }: { s: Snapshot; setup: () => void }) {
  const batch = s.imports
  if (!batch) return null
  const { phase, total, completed, pending, ready, failed, file, entryId, lastError } = batch
  const ended = phase === 'stopped' || phase === 'complete'
  const percent = phase === 'transcribing' && entryId ? (s.progress[entryId] ?? 0) : undefined
  const cloud = s.prefs.meeting === 'openai'
  const modelReady = cloud
    ? s.keys.openai
    : s.models.some((m) => m.id === s.prefs.meeting && m.installed)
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
  const summary =
    ready || pending
      ? detail
      : (lastError && translateMessage(lastError)) || t('Файлы не добавлены', 'No files added')
  const position = ended ? completed : Math.min(completed + 1, total)
  const Icon = !ended ? LoaderCircle : failed ? CircleAlert : phase === 'stopped' ? Square : Check
  return (
    <div className="import-queue">
      <Icon aria-hidden size={16} className={ended ? '' : 'spin'} />
      <div role="status" className="import-summary">
        <strong>
          {title} {position} / {total}
          {percent != null && ' · ' + percent + '%'}
        </strong>
        <span
          data-hint={
            ended
              ? [detail, lastError && translateMessage(lastError)].filter(Boolean).join(' · ')
              : file
          }
        >
          {ended ? summary : file}
        </span>
      </div>
      {ended ? (
        <>
          {pending > 0 && (
            <button
              className="secondary"
              onClick={modelReady ? act({ op: 'transcribeImports' }) : setup}
            >
              {modelReady
                ? t('Расшифровать', 'Transcribe') + (cloud ? ' · OpenAI' : '')
                : t('Настроить модель', 'Set up model')}
            </button>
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
