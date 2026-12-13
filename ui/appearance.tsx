import { useId, type ReactNode } from 'react'
import { accents, normalizeAccent, defaults, type Preferences } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { Toggle } from './common'
import { Select } from './controls'
import { LanguagePicker } from './language'

const themes = ['system', 'light', 'dark'] as const
const storageKey = 'resona.appearance'

type AppearancePrefs = Pick<Preferences, 'theme' | 'accent' | 'glass'>

function setAppearance({ theme, accent, glass }: AppearancePrefs) {
  Object.assign(document.documentElement.dataset, {
    theme,
    accent,
    glass: String(glass),
  })
}

// Restore public display preferences before mounting the renderer or loading the vault.
let saved: Partial<AppearancePrefs> | undefined
try {
  saved = JSON.parse(localStorage.getItem(storageKey) ?? 'null') ?? undefined
} catch {}
setAppearance({
  theme: saved?.theme && themes.includes(saved.theme) ? saved.theme : defaults.theme,
  accent: normalizeAccent(saved?.accent ?? defaults.accent),
  glass: typeof saved?.glass === 'boolean' ? saved.glass : defaults.glass,
})

export function applyAppearance({ theme, accent, glass }: Preferences): void {
  const appearance = { theme, accent, glass }
  setAppearance(appearance)
  try {
    const value = JSON.stringify(appearance)
    if (localStorage.getItem(storageKey) !== value) localStorage.setItem(storageKey, value)
  } catch {}
}

function Row({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="row">
      <span>
        <strong>{title}</strong>
      </span>
      {children}
    </div>
  )
}

export function Appearance({
  prefs,
  change,
}: {
  prefs: Preferences
  change: (patch: Partial<Preferences>) => void
}) {
  const accentGroup = useId()
  const labels = {
    green: t('Зелёный', 'Green'),
    blue: t('Синий', 'Blue'),
    pink: t('Розовый', 'Pink'),
    purple: t('Фиолетовый', 'Purple'),
    orange: t('Оранжевый', 'Orange'),
    red: t('Красный', 'Red'),
  }
  const theme = t('Тема', 'Theme')
  const accentColor = t('Цвет акцента', 'Accent color')
  const glass = t('Полупрозрачность', 'Translucency')
  return (
    <div className="appearance">
      <h2>{t('Язык', 'Language')}</h2>
      <div className="group">
        <Row title={t('Язык интерфейса', 'Interface language')}>
          <LanguagePicker />
        </Row>
      </div>
      <h2>{t('Внешний вид', 'Appearance')}</h2>
      <div className="group appearance-options">
        <Row title={theme}>
          <Select
            aria-label={theme}
            value={prefs.theme}
            onChange={(event) => change({ theme: event.target.value as Preferences['theme'] })}
          >
            <option value="system">{t('Системная', 'System')}</option>
            <option value="light">{t('Светлая', 'Light')}</option>
            <option value="dark">{t('Тёмная', 'Dark')}</option>
          </Select>
        </Row>
        <Row title={accentColor}>
          <div className="appearance-swatches" role="radiogroup" aria-label={accentColor}>
            {accents.map((accent) => (
              <label key={accent} data-accent={accent} data-hint={labels[accent]}>
                <input
                  type="radio"
                  name={accentGroup}
                  aria-label={labels[accent]}
                  checked={prefs.accent === accent}
                  onChange={() => change({ accent })}
                />
                <span aria-hidden="true" />
              </label>
            ))}
          </div>
        </Row>
        <Row title={glass}>
          <Toggle label={glass} checked={prefs.glass} onChange={(value) => change({ glass: value })} />
        </Row>
      </div>
    </div>
  )
}
