import {
  effortChoices,
  periods,
  type Effort,
  type Preferences,
  type Provider,
  type Schedule,
} from '../desktop/domain'
import { locale, t } from '../desktop/i18n'
import { Toggle, providers } from './common'
import { Select } from './controls'

type Props = { prefs: Preferences; patch: (p: Partial<Preferences>) => void }
export function Reasoning({ prefs, patch }: Props) {
  const { provider, models, effort } = prefs
  const options = effortChoices(provider, models[provider])
  if (options.length === 1) return null
  const label = t('Глубина анализа', 'Reasoning effort')
  const labels = {
    auto: t('Как у модели', 'Model default'),
    none: t('Без рассуждений', 'Off'),
    low: t('Низкая · быстрее', 'Low · faster'),
    medium: t('Средняя', 'Medium'),
    high: t('Высокая', 'High'),
  }
  return (
    <div className="row">
      <strong>{label}</strong>
      <Select
        aria-label={label}
        value={options.includes(effort[provider]) ? effort[provider] : 'auto'}
        onChange={(event) => patch({ effort: { ...effort, [provider]: event.target.value as Effort } })}
      >
        {options.map((key) => (
          <option key={key} value={key}>
            {labels[key]}
          </option>
        ))}
      </Select>
    </div>
  )
}

export function SummarySettings({ prefs, patch }: Props) {
  return (
    <>
      <h2>{t('Выжимки встреч', 'Meeting summaries')}</h2>
      <p className="hint">
        {t(
          'ИИ получит текст встреч за день или 7 дней. Готовая заметка появится в разделе «Все записи».',
          'AI receives meeting text for the day or the past 7 days. Find summaries in All recordings.',
        )}
      </p>
      {periods.map((period) => {
        const s = prefs.schedules[period]
        const daily = period === 'daily'
        const label = daily ? t('Каждый день', 'Daily') : t('Каждую неделю', 'Weekly')
        function change(changes: Partial<Schedule>) {
          const next = { ...s, ...changes }
          if (
            next.enabled &&
            (!s.enabled || changes.weekday !== undefined || changes.time !== undefined)
          )
            next.since = Date.now()
          if (changes.enabled && !next.model) {
            next.provider = prefs.provider
            next.model = prefs.models[next.provider]
          }
          patch({ schedules: { ...prefs.schedules, [period]: next } })
        }
        return (
          <div key={period} className="group digest-settings">
            <div className="row">
              <strong>{label}</strong>
              <Toggle label={label} checked={s.enabled} onChange={(enabled) => change({ enabled })} />
            </div>
            {s.enabled && (
              <>
                <div className="digest-details">
                  <div className="digest-time">
                    {!daily && (
                      <div className="field">
                        {t('День недели', 'Weekday')}
                        <Select
                          aria-label={t('День недели', 'Weekday')}
                          value={String(s.weekday)}
                          onChange={(e) => change({ weekday: Number(e.target.value) })}
                        >
                          {[1, 2, 3, 4, 5, 6, 0].map((day) => (
                            <option value={day} key={day}>
                              {new Date(2026, 1, 1 + day).toLocaleDateString(locale(), {
                                weekday: 'long',
                              })}
                            </option>
                          ))}
                        </Select>
                      </div>
                    )}
                    <label className="field">
                      {t('Время', 'Local time')}
                      <input
                        aria-label={label + ' · ' + t('Время', 'Time')}
                        value={s.time}
                        maxLength={5}
                        placeholder="18:00"
                        onChange={(e) => change({ time: e.target.value })}
                        onBlur={() => {
                          if (/^\d:\d\d$/.test(s.time)) change({ time: '0' + s.time })
                        }}
                      />
                    </label>
                  </div>
                  <div className="ai-pair">
                    <div className="field">
                      {t('Провайдер', 'Provider')}
                      <Select
                        value={s.provider}
                        aria-label={label + ' · ' + t('Провайдер', 'Provider')}
                        onChange={(e) => {
                          const provider = e.target.value as Provider
                          change({ provider, model: prefs.models[provider] })
                        }}
                      >
                        {Object.entries(providers).map(([id, name]) => (
                          <option key={id} value={id}>
                            {name}
                          </option>
                        ))}
                      </Select>
                    </div>
                    <label className="field">
                      {t('Модель', 'Model')}
                      <input
                        value={s.model}
                        maxLength={200}
                        spellCheck={false}
                        aria-label={label + ' · ' + t('Модель', 'Model')}
                        onChange={(e) => change({ model: e.target.value })}
                      />
                    </label>
                  </div>
                </div>
                <label className="field">
                  {t('Промпт', 'Prompt')}
                  <textarea
                    rows={3}
                    maxLength={6000}
                    aria-label={label + ' · ' + t('Промпт', 'Prompt')}
                    value={s.prompt}
                    onChange={(e) => change({ prompt: e.target.value })}
                    placeholder={t(
                      'Итоги, решения и задачи с ответственными и сроками',
                      'Outcomes, decisions and action items with owners and deadlines',
                    )}
                  />
                </label>
              </>
            )}
          </div>
        )
      })}
    </>
  )
}
