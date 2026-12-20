import { t } from '../desktop/i18n'
import './beta-badge.css'

export function BetaBadge({ inline = false }: { readonly inline?: boolean }) {
  const hint = t(
    'Мы недавно добавили эту функцию и ещё тестируем её. Возможны ошибки.',
    'We recently added this feature and are still testing it. You may run into bugs.',
  )
  return (
    <span
      className="beta-badge"
      tabIndex={inline ? undefined : 0}
      aria-hidden={inline || undefined}
      data-hint={hint}
      aria-description={hint}
    >
      {t('Бета', 'Beta')}
    </span>
  )
}
