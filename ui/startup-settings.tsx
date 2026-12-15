import { useEffect, useState } from 'react'
import type { StartupState } from '../desktop/startup'
import { t } from '../desktop/i18n'
import { Toggle, call } from './common'
import { Select } from './controls'
import './startup-settings.css'

type ClosePreferences = { quitToTray: boolean }

export function StartupSettings({
  mac,
  prefs,
  patch,
  startup,
  onOpenStartupSettings,
}: {
  mac: boolean
  prefs: ClosePreferences
  patch: (changes: Partial<ClosePreferences>) => void
  startup: StartupState
  onOpenStartupSettings: () => void
}) {
  const [state, setState] = useState(startup)
  const [pending, setPending] = useState(false)
  useEffect(() => setState(startup), [startup])
  const launchLabel = t('Открывать Resona при входе в систему', 'Open Resona at login')
  const closeLabel = mac
    ? t('При закрытии окна или нажатии ⌘Q', 'When closing the window or pressing ⌘Q')
    : t('При закрытии окна', 'When closing the window')
  const needsSettings =
    state.status === 'requires-approval' || state.status === 'blocked' || state.status === 'error'
  async function changeStartup(enabled: boolean) {
    setPending(true)
    try {
      const result = await call<StartupState>({ op: 'setStartup', enabled })
      if (result) setState(result)
    } finally {
      setPending(false)
    }
  }
  const status =
    state.status === 'requires-approval'
      ? t(
          'Разрешите Resona в «Основные → Объекты входа и расширения».',
          'Allow Resona in General → Login Items & Extensions.',
        )
      : state.status === 'blocked'
        ? t(
            'Автозапуск отключён в Windows. Разрешите Resona в системных настройках.',
            'Windows has disabled automatic startup. Enable Resona in system settings.',
          )
        : state.status === 'error'
          ? t(
              'Не удалось проверить автозапуск. Проверьте системные настройки.',
              'Could not check automatic startup. Check system settings.',
            )
          : state.reason === 'isolated-profile'
            ? t(
                'Автозапуск недоступен для отдельного тестового профиля.',
                'Automatic startup is unavailable for an isolated test profile.',
              )
            : state.reason === 'development'
              ? t(
                  'Автозапуск доступен в установленном приложении.',
                  'Automatic startup is available in the installed app.',
                )
              : state.reason === 'platform'
                ? t(
                    'Автозапуск недоступен в этой системе.',
                    'Automatic startup is unavailable on this system.',
                  )
                : t(
                    'Применяется сразу и сохраняется только на этом компьютере.',
                    'Applies immediately and is saved only on this computer.',
                  )
  return (
    <>
      <h2>{t('Поведение приложения', 'App behavior')}</h2>
      <div className="group startup-settings">
        <div className="row startup-close-row">
          <span>
            <strong>{closeLabel}</strong>
            <small>
              {mac
                ? t(
                    'В строке меню диктовка остаётся доступна.',
                    'Dictation stays available in the menu bar.',
                  )
                : t(
                    'В трее диктовка остаётся доступна.',
                    'Dictation remains available when hidden in the tray.',
                  )}
            </small>
          </span>
          <Select
            aria-label={closeLabel}
            value={prefs.quitToTray ? 'tray' : 'quit'}
            onChange={(event) => patch({ quitToTray: event.target.value === 'tray' })}
          >
            <option value="tray">
              {mac ? t('В строку меню', 'Hide in Menu Bar') : t('В трей', 'Hide in tray')}
            </option>
            <option value="quit">{t('Завершить приложение', 'Quit the app')}</option>
          </Select>
        </div>
        <div className="row">
          <span>
            <strong>{launchLabel}</strong>
            <small role="status">{status}</small>
          </span>
          <Toggle
            label={launchLabel}
            checked={state.registered || state.enabled}
            disabled={pending || !state.available}
            onChange={(enabled) => void changeStartup(enabled)}
          />
        </div>
        {needsSettings && (
          <div className="startup-system-action">
            <button type="button" className="secondary" onClick={onOpenStartupSettings}>
              {t('Системные настройки', 'System settings')}
            </button>
          </div>
        )}
      </div>
    </>
  )
}
