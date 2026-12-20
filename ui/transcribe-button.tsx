import { modelRating, meetingChoices } from './model-accuracy'
import { AudioLines, Check, ChevronDown, RotateCcw } from 'lucide-react'
import type { Snapshot } from '../desktop/domain'
import { t } from '../desktop/i18n'
import type { MeetingModel } from '../speech/types'
import { modelNames } from './common'
import { ActionMenu } from './controls'
import './transcribe-button.css'

export function TranscribeButton({
  s,
  label,
  setup,
  onRun,
  disabled,
  primary,
  recording,
}: {
  s: Snapshot
  label: string
  setup: () => void
  onRun: (id: MeetingModel) => void
  disabled?: boolean
  primary?: boolean
  recording?: boolean
}) {
  const available: MeetingModel[] = meetingChoices(s.prefs).filter((id) =>
    s.models.some((m) => m.id === id && m.installed),
  )
  // Only offer the cloud if the user has explicitly selected and configured it.
  if (s.prefs.meeting === 'openai' && s.keys.openai) available.push('openai')
  const selected = available.find((id) => id === s.prefs.meeting) ?? available[0]
  const style = primary ? 'primary' : 'secondary'
  if (!selected && !disabled)
    return (
      <button
        className={`${style} transcription-main`}
        onClick={setup}
        aria-label={t('Настроить модель', 'Set up model')}
        data-hint={t('Настроить модель', 'Set up model')}
      >
        <AudioLines size={14} />
        <span className="transcription-label">{t('Настроить модель', 'Set up model')}</span>
      </button>
    )
  const action = (
    <button
      className={`${style} transcription-main`}
      aria-label={label}
      disabled={disabled}
      onClick={() => onRun(selected)}
      data-hint={label}
    >
      {recording ? <RotateCcw size={14} /> : <AudioLines size={14} />}
      <span className="transcription-label">
        {label}
        {selected === 'openai' && ' · OpenAI'}
      </span>
    </button>
  )
  if (available.length < 2 || disabled) return action
  return (
    <div className="transcription-actions">
      {action}
      <ActionMenu
        label={t('Расшифровать с помощью…', 'Transcribe with…')}
        icon={<ChevronDown size={14} />}
        items={available.map((id) => ({
          text: modelNames[id],
          detail: modelRating(id, s.prefs),
          icon: id === selected ? <Check /> : <AudioLines />,
          run: () => onRun(id),
        }))}
      />
    </div>
  )
}
