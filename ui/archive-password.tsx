import { t } from '../desktop/i18n'
import type { ArchiveDraft } from './archive-connection'
import { Toggle } from './common'
import { CopyPassword } from './library-encryption'

export function ArchivePassword({
  draft,
  local,
  connected,
  hasPassword,
  busy,
  change,
  create,
}: {
  readonly draft: ArchiveDraft
  readonly local: boolean
  readonly connected: boolean
  readonly hasPassword: boolean
  readonly busy: boolean
  readonly change: (value: { existingKey?: string; reuseLocal?: boolean }) => void
  readonly create: () => void
}) {
  const { password, existingKey, reuseLocal } = draft
  if (connected && !hasPassword)
    return (
      <p className="failed" role="alert">
        {t(
          'Пароль архива не сохранён. Подключите архив заново, чтобы ввести пароль.',
          'Your archive password is missing. Reconnect the archive to enter it.',
        )}
      </p>
    )
  if (draft.mode === 'existing' && !connected)
    return (
      <div className="archive-password">
        {local && (
          <div className="row">
            <span>
              <strong>{t('Использовать пароль этой библиотеки', 'Use this library’s password')}</strong>
              <small>
                {t(
                  'Включите, если архив создан с тем же паролем Resona.',
                  'Enable if the archive uses the same Resona password.',
                )}
              </small>
            </span>
            <Toggle
              label={t('Использовать пароль этой библиотеки', 'Use this library’s password')}
              checked={reuseLocal}
              disabled={busy}
              onChange={(reuseLocal) => change({ reuseLocal })}
            />
          </div>
        )}
        {!(local && reuseLocal) && (
          <label className="sync-input">
            <span id="archive-password-label">
              {t('Пароль Resona для этого архива', 'Resona password for this archive')}
            </span>
            <input
              name="resona-archive-password"
              aria-labelledby="archive-password-label"
              aria-describedby="archive-password-hint"
              disabled={busy}
              type="password"
              maxLength={4096}
              autoComplete="off"
              value={existingKey}
              placeholder={t(
                'Вставьте пароль с первого устройства',
                'Paste the password from your first device',
              )}
              onChange={(e) => change({ existingKey: e.target.value })}
            />
            <small className="hint" id="archive-password-hint">
              {local
                ? t(
                    'После подключения этот пароль также защитит местную библиотеку.',
                    'After connecting, this password will also protect your local library.',
                  )
                : t(
                    'На первом устройстве: Данные → Скопировать пароль.',
                    'On your first device: Data → Copy password.',
                  )}
            </small>
          </label>
        )}
      </div>
    )
  return (
    <div className="row archive-password">
      <span>
        <strong>
          {local ? t('Пароль архива', 'Archive password') : t('Пароль Resona', 'Resona password')}
        </strong>
        <small>
          {local
            ? t(
                'Пароли архива и библиотеки различаются. Синхронизируйте записи, чтобы защитить библиотеку паролем архива.',
                'Your archive and library passwords differ. Sync to use the archive password for both.',
              )
            : password || connected
              ? t(
                  'Сохраните пароль в менеджере паролей для подключения других устройств.',
                  'Save the password in a password manager to connect other devices.',
                )
              : t(
                  'Создайте пароль для нового архива и сохраните его в менеджере паролей.',
                  'Create a password for the new archive and save it in a password manager.',
                )}
        </small>
      </span>
      {password || connected ? (
        <CopyPassword
          archive
          value={connected ? undefined : password}
          label={local ? t('Скопировать пароль архива', 'Copy archive password') : undefined}
        />
      ) : (
        <button className="secondary" disabled={busy} onClick={create}>
          {t('Создать пароль', 'Create password')}
        </button>
      )}
    </div>
  )
}
