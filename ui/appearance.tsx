import { useId, type ReactNode } from 'react'
import { accents, normalizeAccent, defaults, type Preferences } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { Toggle } from './common'
import { Select } from './controls'
import { LanguagePicker } from './language'

const themes = ['system', 'light', 'dark'] as const
const styles = ['standard', 'clean'] as const
const storageKey = 'resona.appearance'

type AppearancePrefs = Pick<Preferences, 'theme' | 'style' | 'accent' | 'glass' | 'dense'>

function setAppearance({ theme, style, accent, glass, dense }: AppearancePrefs) {
  Object.assign(document.documentElement.dataset, {
    theme,
    style,
    accent,
    glass: String(glass),
    dense: String(dense),
  })
}

// Restore public display preferences before mounting the renderer or loading the vault.
let saved: Partial<AppearancePrefs> | undefined
try {
  saved = JSON.parse(localStorage.getItem(storageKey) ?? 'null') ?? undefined
} catch {}
setAppearance({
  theme: saved?.theme && themes.includes(saved.theme) ? saved.theme : defaults.theme,
  style: saved?.style && styles.includes(saved.style) ? saved.style : defaults.style,
  accent: normalizeAccent(saved?.accent ?? defaults.accent),
  dense: saved?.dense === true,
  glass: typeof saved?.glass === 'boolean' ? saved.glass : defaults.glass,
})

export function applyAppearance({ theme, style, accent, glass, dense }: Preferences): void {
  const appearance = { theme, style, accent, glass, dense }
  setAppearance(appearance)
  try {
    const value = JSON.stringify(appearance)
    if (localStorage.getItem(storageKey) !== value) localStorage.setItem(storageKey, value)
  } catch {}
}

function Row({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="row">
      <span>{title}</span>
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
  const style = t('Палитра', 'Palette')
  const accentColor = t('Цвет акцента', 'Accent color')
  const density = t('Компактный интерфейс', 'Compact layout')
  const glass = t('Полупрозрачность', 'Translucency')
  const pinned = t('Компактная панель поверх окон', 'Keep the compact bar on top')

  return (
    <div className="appearance">
      <div className="group">
        <Row title={t('Язык интерфейса', 'Interface language')}>
          <LanguagePicker />
        </Row>
      </div>
      <div className="group appearance-options">
        <div className="field">
          {theme}
          <Select
            aria-label={theme}
            value={prefs.theme}
            onChange={(event) => change({ theme: event.target.value as Preferences['theme'] })}
          >
            <option value="system">{t('Системная', 'System')}</option>
            <option value="light">{t('Светлая', 'Light')}</option>
            <option value="dark">{t('Тёмная', 'Dark')}</option>
          </Select>
        </div>
        <div className="field">
          {style}
          <Select
            aria-label={style}
            value={prefs.style}
            onChange={(event) => change({ style: event.target.value as Preferences['style'] })}
          >
            <option value="standard">{t('Холодная', 'Cool')}</option>
            <option value="clean">{t('Контрастная', 'Monochrome')}</option>
          </Select>
        </div>
        <div className="field appearance-accent">
          <span>{accentColor}</span>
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
        </div>
      </div>
      <div className="group">
        <Row title={glass}>
          <Toggle label={glass} checked={prefs.glass} onChange={(value) => change({ glass: value })} />
        </Row>
        <Row title={density}>
          <Toggle
            label={density}
            checked={prefs.dense}
            onChange={(value) => change({ dense: value })}
          />
        </Row>
        <Row title={pinned}>
          <Toggle
            label={pinned}
            checked={prefs.pinned}
            onChange={(value) => change({ pinned: value })}
          />
        </Row>
      </div>
    </div>
  )
}
