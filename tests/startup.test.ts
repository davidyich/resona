import assert from 'node:assert/strict'
import { test } from 'node:test'
import type { LoginItemSettings, LoginItemSettingsOptions, Settings } from 'electron'
import { StartupController, startupSettingsUrl } from '../desktop/startup'

function fixture(platform: NodeJS.Platform = 'darwin', packaged = true, argv: string[] = []) {
  let item: LoginItemSettings = {
    openAtLogin: false,
    wasOpenedAtLogin: false,
    status: 'not-registered',
    executableWillLaunchAtLogin: false,
    launchItems: [],
  }
  const reads: (LoginItemSettingsOptions | undefined)[] = []
  const writes: Settings[] = []
  const app = {
    isPackaged: packaged,
    getLoginItemSettings(query?: LoginItemSettingsOptions) {
      reads.push(query)
      return item
    },
    setLoginItemSettings(settings: Settings) {
      writes.push(settings)
      item = {
        ...item,
        // Electron reads openAtLogin under AppUserModelID, not custom name.
        openAtLogin: platform === 'win32' ? false : !!settings.openAtLogin,
        launchItems:
          platform === 'win32' && settings.openAtLogin
            ? [
                {
                  name: 'Resona',
                  path: settings.path!,
                  args: settings.args!,
                  scope: 'user',
                  enabled: !!settings.enabled,
                },
              ]
            : [],
        executableWillLaunchAtLogin: !!settings.openAtLogin,
        status: settings.openAtLogin ? 'enabled' : 'not-registered',
      }
    },
  }
  const controller = new StartupController(app, {
    platform,
    execPath: 'C:\\Program Files\\Resona\\Resona.exe',
    argv,
  })
  return {
    app,
    controller,
    reads,
    writes,
    update: (changes: Partial<LoginItemSettings>) => {
      item = { ...item, ...changes }
    },
  }
}

test('construction and reads never register a login item or restore revoked consent', () => {
  const { controller, writes, update } = fixture()
  assert.equal(writes.length, 0)
  assert.equal(controller.read().status, 'disabled')
  update({ openAtLogin: true, status: 'enabled' })
  assert.equal(controller.read().enabled, true)
  update({ openAtLogin: false, status: 'not-registered' })
  assert.equal(controller.read().enabled, false)
  assert.equal(writes.length, 0)
})

test('explicit macOS changes are read back and reset removes registration', () => {
  const { controller, writes, reads } = fixture()
  assert.equal(controller.set(true).enabled, true)
  assert.deepEqual(writes, [{ type: 'mainAppService', openAtLogin: true }])
  assert.deepEqual(reads, [{ type: 'mainAppService' }])
  assert.equal(controller.reset().status, 'disabled')
  assert.equal(writes.at(-1)?.openAtLogin, false)
})

test('macOS pending approval is registered but never reported as enabled', () => {
  const { controller, app, update } = fixture()
  app.setLoginItemSettings = () => update({ status: 'requires-approval', openAtLogin: false })
  assert.deepEqual(controller.set(true), {
    available: true,
    enabled: false,
    registered: true,
    status: 'requires-approval',
  })
})

test('Windows uses the same executable and arguments for set and read', () => {
  const { controller, reads, writes } = fixture('win32')
  assert.equal(controller.set(true).enabled, true)
  assert.deepEqual(reads.at(-1), { path: 'C:\\Program Files\\Resona\\Resona.exe', args: [] })
  assert.deepEqual(writes.at(-1), {
    path: 'C:\\Program Files\\Resona\\Resona.exe',
    args: [],
    openAtLogin: true,
    enabled: true,
    name: 'Resona',
  })
  assert.equal(controller.set(false).enabled, false)
  assert.equal(writes.at(-1)?.enabled, false)
})

test('Windows Startup Apps denial survives read even when the registry entry exists', () => {
  const { controller, update, writes } = fixture('win32')
  update({
    openAtLogin: false,
    executableWillLaunchAtLogin: false,
    launchItems: [
      {
        name: 'Resona',
        path: 'C:\\Program Files\\Resona\\Resona.exe',
        args: [],
        scope: 'user',
        enabled: false,
      },
    ],
  })
  assert.deepEqual(controller.read(), {
    available: true,
    registered: true,
    enabled: false,
    status: 'blocked',
  })
  assert.equal(writes.length, 0)
  update({
    executableWillLaunchAtLogin: true,
    launchItems: [
      {
        name: 'Resona',
        path: 'C:\\Program Files\\Resona\\Resona.exe',
        args: [],
        scope: 'user',
        enabled: false,
      },
    ],
  })
  assert.equal(
    controller.read().status,
    'blocked',
    'Another enabled entry must not hide our disabled entry',
  )
})

test('Windows ignores other launch entries and stale AppUserModelID registration', () => {
  const { controller, update } = fixture('win32')
  update({
    openAtLogin: true,
    executableWillLaunchAtLogin: true,
    launchItems: [
      { name: 'Other', path: 'Resona.exe', args: [], scope: 'user', enabled: true },
      { name: 'Resona', path: 'Resona.exe', args: [], scope: 'machine', enabled: true },
      { name: 'Resona', path: 'Resona.exe', args: ['--other-profile'], scope: 'user', enabled: true },
    ],
  })
  assert.equal(controller.read().registered, false)
  assert.equal(controller.read().status, 'disabled')
})

test('development, unsupported systems and isolated profiles never touch system login items', () => {
  for (const [platform, packaged, argv, reason] of [
    ['darwin', false, [], 'development'],
    ['linux', true, [], 'platform'],
    ['darwin', true, ['--user-data-dir=/tmp/resona-test'], 'isolated-profile'],
    ['win32', true, ['--user-data-dir', 'C:\\Temp\\resona-test'], 'isolated-profile'],
  ] as const) {
    const { controller, reads, writes } = fixture(platform, packaged, [...argv])
    assert.equal(controller.read().reason, reason)
    assert.equal(controller.read().available, false)
    assert.throws(() => controller.set(true))
    controller.reset()
    assert.equal(reads.length, 0)
    assert.equal(writes.length, 0)
  }
})

test('silent registration failure, read failure and thrown OS errors cannot appear successful', () => {
  const { controller, app } = fixture()
  app.setLoginItemSettings = () => {}
  assert.throws(() => controller.set(true))
  app.getLoginItemSettings = () => {
    throw Error('OS read failed')
  }
  assert.equal(controller.read().status, 'error')
  assert.throws(() => controller.set(true))
  app.setLoginItemSettings = () => {
    throw Error('OS write failed')
  }
  assert.throws(() => controller.set(true))
})

test('failed unregister is surfaced instead of confirming profile reset', () => {
  const { controller, app, update } = fixture()
  update({ openAtLogin: true, status: 'enabled' })
  app.setLoginItemSettings = () => {}
  assert.throws(() => controller.reset())
})

test('system settings links are restricted to the known supported system panes', () => {
  assert.equal(
    startupSettingsUrl('darwin'),
    'x-apple.systempreferences:com.apple.LoginItems-Settings.extension',
  )
  assert.equal(startupSettingsUrl('win32'), 'ms-settings:startupapps')
  assert.equal(startupSettingsUrl('linux'), undefined)
})
