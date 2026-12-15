import { useState } from 'react'
import { RotateCcw } from 'lucide-react'
import { t } from '../desktop/i18n'

export function PromptField({
  label,
  hint,
  value,
  standard,
  change,
}: {
  label: string
  hint: string
  value: string
  standard: string
  change: (text: string) => void
}) {
  // An empty saved preference follows the interface language. Allow selecting
  // all and deleting while editing without immediately refilling the field.
  const [cleared, clear] = useState(false)
  const text = value || (cleared ? '' : standard)
  return (
    <>
      <label className="field prompt-field">
        {label}
        <textarea
          className="prompt"
          rows={5}
          maxLength={6000}
          spellCheck={false}
          aria-label={label}
          value={text}
          onChange={(event) => {
            const next = event.target.value
            clear(!next)
            change(next === standard ? '' : next)
          }}
          onBlur={() => clear(false)}
        />
      </label>
      <div className="check-inline">
        <small>{hint}</small>
        <button
          type="button"
          className="secondary"
          disabled={text === standard}
          onClick={() => {
            clear(false)
            change('')
          }}
        >
          <RotateCcw size={15} />
          {t('Вернуть исходный', 'Restore default')}
        </button>
      </div>
    </>
  )
}
