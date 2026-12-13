import { t, uiLanguage, type UiLanguage } from '../desktop/i18n'
import { Select } from './controls'
import { call } from './common'
import { Globe } from 'lucide-react'

export function LanguagePicker({
  toolbar = false,
  onPick,
}: {
  toolbar?: boolean
  onPick?: (value: UiLanguage) => void
}) {
  return (
    <Select
      aria-label={t('Язык интерфейса', 'Interface language')}
      className={toolbar ? 'toolbar-language' : 'settings-language'}
      leadingIcon={toolbar && <Globe aria-hidden="true" />}
      value={uiLanguage()}
      onChange={(event) => {
        const value = event.target.value as UiLanguage
        if (onPick) onPick(value)
        else void call({ op: 'uiLanguage', value })
      }}
    >
      <option value="ru">Русский</option>
      <option value="en">English</option>
    </Select>
  )
}
