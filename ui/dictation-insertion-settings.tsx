import { t } from '../desktop/i18n'
import { Select } from './controls'

export function DictationInsertionSettings({
  value,
  onChange,
  disabled,
}: {
  readonly value: 'instant' | 'animated'
  readonly onChange: (value: 'instant' | 'animated') => void
  readonly disabled?: boolean
}) {
  const label = t('Вставка диктовки', 'Dictation insertion')
  return (
    <div className="row">
      <span>
        <strong>{label}</strong>
        <small>
          {t(
            'Как вставлять готовый текст в приложение.',
            'How to insert the finished text into an app.',
          )}
        </small>
      </span>
      <Select
        aria-label={label}
        value={value}
        disabled={disabled}
        onChange={(event) => {
          const next = event.target.value
          if (next === 'instant' || next === 'animated') onChange(next)
        }}
      >
        <option value="instant">{t('Сразу', 'Instantly')}</option>
        <option value="animated">{t('Постепенно, по буквам', 'Gradually, letter by letter')}</option>
      </Select>
    </div>
  )
}
