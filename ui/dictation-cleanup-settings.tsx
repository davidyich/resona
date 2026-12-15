import type { ReactNode } from 'react'
import { PromptField } from './prompt-field'
import { defaults, type Preferences, type Provider } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { cleanupPromptFor } from '../desktop/dictation-cleanup-prompt'
import { Toggle, providers } from './common'
import { Select } from './controls'

export function DictationCleanupSettings({
  probe,
  report,
  draft,
  patch,
  secret,
}: {
  probe: ReactNode
  report: ReactNode
  draft: Preferences
  patch: (changes: Partial<Preferences>) => void
  secret: (id: Provider, label: string, action: ReactNode) => ReactNode
}) {
  const label = t('Подправлять диктовку с ИИ', 'Polish dictation with AI')
  return (
    <>
      <h2>{t('Обработка диктовки', 'Dictation cleanup')}</h2>
      <div className="group ai-connection">
        <div className="row">
          <span>
            <strong>{label}</strong>
            <small>
              {t(
                'ИИ исправляет пунктуацию и отдельные ошибки. Провайдер получает только текст диктовки. Оригинал остаётся в библиотеке.',
                'AI fixes punctuation and individual recognition errors. Only the dictated text goes to the provider. The original stays in your library.',
              )}
            </small>
          </span>
          <Toggle
            label={label}
            checked={draft.dictationCleanup}
            onChange={(dictationCleanup) => patch({ dictationCleanup })}
          />
        </div>
        {draft.dictationCleanup && (
          <>
            <div className="ai-pair cleanup-pair">
              <div className="field">
                {t('Провайдер', 'Provider')}
                <Select
                  aria-label={t('Провайдер диктовки', 'Dictation provider')}
                  value={draft.cleanupProvider}
                  onChange={(event) =>
                    patch({
                      cleanupProvider: event.target.value as Provider,
                      cleanupModel: event.target.value === 'openai' ? defaults.cleanupModel : '',
                    })
                  }
                >
                  {(Object.keys(providers) as Provider[]).map((id) => (
                    <option key={id} value={id}>
                      {providers[id]}
                    </option>
                  ))}
                </Select>
              </div>
              <label className="field">
                {t('Модель · API ID', 'Model · API ID')}
                <input
                  value={draft.cleanupModel}
                  maxLength={200}
                  placeholder={
                    draft.cleanupProvider === 'openai'
                      ? defaults.cleanupModel
                      : t('API ID выбранного провайдера', 'API ID from your provider')
                  }
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(event) => patch({ cleanupModel: event.target.value })}
                />
              </label>
            </div>
            <div className="ai-auth">
              {secret(
                draft.cleanupProvider,
                t('Ключ ', 'API key for ') + providers[draft.cleanupProvider],
                probe,
              )}
            </div>
            {report}
            <PromptField
              label={t('Промпт диктовки', 'Dictation prompt')}
              hint={t(
                'Resona проверяет, что правка сохраняет слова, их порядок и числа. Если проверка не прошла, вставляется исходный текст.',
                'Resona checks the words, their order and numbers. If the check fails, the original text is inserted.',
              )}
              value={draft.cleanupPrompt}
              standard={cleanupPromptFor()}
              change={(cleanupPrompt) => patch({ cleanupPrompt })}
            />
            {!draft.cleanupModel.trim() && (
              <p className="hint">
                {t(
                  'Укажите API ID быстрой модели выбранного провайдера. Названия моделей у провайдеров могут отличаться.',
                  'Enter the API ID of a fast model from the selected provider. Model names can differ between providers.',
                )}
              </p>
            )}
            <p className="hint">
              {t(
                'Выбирайте быструю модель без рассуждений. Если ответ задержится дольше секунды или произойдёт ошибка, вставится исходный текст. Длинные диктовки пропускаются. Действует тариф провайдера.',
                'Choose a fast model without reasoning. Delays over one second or errors keep the original text. Long dictations are skipped. Provider charges apply.',
              )}
            </p>
          </>
        )}
      </div>
    </>
  )
}
