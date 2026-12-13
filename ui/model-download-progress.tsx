import { Spinner } from './spinner'
import { X } from 'lucide-react'
import { locale, t } from '../desktop/i18n'
import { IconButton, modelSize } from './common'
import './speech-models.css'

export function ModelDownloadProgress({
  fraction,
  speed,
  label,
  cancel,
  stopping = false,
  compact = false,
}: {
  fraction: number
  speed?: number
  label: string
  cancel: () => void
  stopping?: boolean
  compact?: boolean
}) {
  const value = Math.max(0, Math.min(1, Number.isFinite(fraction) ? fraction : 0))
  const percent = new Intl.NumberFormat(locale(), {
    style: 'percent',
    maximumFractionDigits: 0,
  }).format(value)
  const rate =
    speed && speed > 0
      ? (speed >= 1e6
          ? modelSize(speed)
          : new Intl.NumberFormat(locale(), { maximumFractionDigits: 1 }).format(speed / 1000) +
            '\u00a0' +
            t('КБ', 'KB')) + t('/с', '/s')
      : undefined
  return (
    <div className={'model-download' + (compact ? ' model-download-compact' : '')}>
      <span className="model-download-fill" aria-hidden style={{ transform: `scaleX(${value})` }} />
      <div
        className="model-download-reading"
        role="progressbar"
        aria-label={label}
        aria-valuenow={Math.floor(value * 100)}
        aria-valuemin={0}
        aria-valuemax={100}
      >
        <Spinner size={15} aria-hidden />
        <span className="model-download-label">
          {stopping ? t('Отменяем…', 'Canceling…') : compact ? percent : label + ' · ' + percent}
        </span>
        {rate && !stopping && <span className="model-download-speed">{rate}</span>}
      </div>
      <IconButton
        label={t('Отменить загрузку ', 'Cancel download of ') + label}
        disabled={stopping}
        onClick={cancel}
      >
        <X size={15} />
      </IconButton>
    </div>
  )
}
