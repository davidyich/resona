import type { App, LoginItemSettingsOptions, Settings } from 'electron'
import { t } from './i18n'

export type StartupState = {
  available: boolean
  /** The operating system will actually launch Resona at login. */
  enabled: boolean
  /** Registration may remain present while the operating system blocks launch. */
  registered: boolean
  status: 'enabled' | 'disabled' | 'requires-approval' | 'blocked' | 'unavailable' | 'error'
  reason?: 'development' | 'isolated-profile' | 'platform'
}

type StartupApp = Pick<App, 'isPackaged' | 'getLoginItemSettings' | 'setLoginItemSettings'>
type StartupOptions = {
  platform: NodeJS.Platform
  execPath: string
  argv?: readonly string[]
  isolatedProfile?: boolean
}

export function startupSettingsUrl(platform: NodeJS.Platform): string | undefined {
  if (platform === 'darwin') return 'x-apple.systempreferences:com.apple.LoginItems-Settings.extension'
  if (platform === 'win32') return 'ms-settings:startupapps'
}

/**
 * Login items belong to this installed application, never to the synced vault.
 * Construction and read() never register or restore a login item. Only an
 * explicit user action calls set(); system revocations survive app restarts.
 */
export class StartupController {
  private readonly reason?: StartupState['reason']
  private readonly query: LoginItemSettingsOptions

  constructor(
    private readonly app: StartupApp,
    private readonly options: StartupOptions,
  ) {
    const isolated =
      options.isolatedProfile ||
      (options.argv ?? process.argv).some(
        (argument) => argument === '--user-data-dir' || argument.startsWith('--user-data-dir='),
      )
    this.reason = isolated
      ? 'isolated-profile'
      : !app.isPackaged
        ? 'development'
        : !['darwin', 'win32'].includes(options.platform)
          ? 'platform'
          : undefined
    // Resona ships with NSIS, not Squirrel: the installed executable is stable
    // across updates. Use the same path and arguments for reading and writing.
    this.query =
      options.platform === 'win32' ? { path: options.execPath, args: [] } : { type: 'mainAppService' }
  }

  read(): StartupState {
    if (this.reason)
      return {
        available: false,
        enabled: false,
        registered: false,
        status: 'unavailable',
        reason: this.reason,
      }
    try {
      const item = this.app.getLoginItemSettings(this.query)
      if (this.options.platform === 'darwin') {
        if (item.status === 'requires-approval')
          return {
            available: true,
            enabled: false,
            registered: true,
            status: 'requires-approval',
          }
        if (item.status === 'not-found')
          return { available: true, enabled: false, registered: false, status: 'error' }
        const enabled = item.openAtLogin && item.status === 'enabled'
        return {
          available: true,
          enabled,
          registered: item.openAtLogin,
          status: enabled ? 'enabled' : 'disabled',
        }
      }
      const ownItem = item.launchItems?.find(
        (entry) => entry.name === 'Resona' && entry.scope === 'user' && entry.args.length === 0,
      )
      // Electron's openAtLogin reads only the AppUserModelID registry value,
      // even when setLoginItemSettings writes a custom name. launchItems reads
      // the actual Run entries; use our named entry for registration and consent.
      const registered = ownItem !== undefined
      const enabled = registered && ownItem.enabled
      return {
        available: true,
        enabled,
        registered,
        status: enabled ? 'enabled' : registered ? 'blocked' : 'disabled',
      }
    } catch {
      return { available: true, enabled: false, registered: false, status: 'error' }
    }
  }

  set(enabled: boolean): StartupState {
    if (typeof enabled !== 'boolean') throw Error('Invalid startup setting')
    if (this.reason)
      throw Error(
        t(
          'Автозапуск доступен в установленном приложении с обычным профилем.',
          'Login launch is available in the installed app with its default profile.',
        ),
      )
    const settings: Settings = {
      ...this.query,
      openAtLogin: enabled,
      ...(this.options.platform === 'win32' ? { enabled, name: 'Resona' } : {}),
    }
    try {
      this.app.setLoginItemSettings(settings)
    } catch {
      throw Error(
        t(
          'Не удалось изменить автозапуск. Проверьте системные настройки.',
          'Could not change login launch. Check system settings.',
        ),
      )
    }
    // Electron returns void and macOS can silently reject registration. Never
    // report success from the write call alone.
    const state = this.read()
    if (
      state.status === 'error' ||
      (enabled && state.status === 'disabled') ||
      (!enabled && state.registered)
    )
      throw Error(
        t(
          'Система не применила настройку автозапуска. Проверьте системные настройки.',
          'The system did not apply the login launch setting. Check system settings.',
        ),
      )
    return state
  }

  /** Used when resetting this installation; isolated/test profiles stay inert. */
  reset(): StartupState {
    if (this.reason) return this.read()
    return this.set(false)
  }
}
