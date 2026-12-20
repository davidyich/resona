import { app, nativeImage, type BrowserWindow, type NativeImage } from 'electron'
import { join } from 'node:path'
import { t } from './i18n'
import { appId, productName, testBuild } from './build-channel'
import { loadLibrary } from './native-library'

type IconState = { dark: boolean; recording?: boolean }
const images = new Map<string, NativeImage>()
const taskbarWindows = new WeakMap<BrowserWindow, { state: IconState }>()
let taskbarButtonMessage: number | undefined

function taskbarMessage() {
  if (taskbarButtonMessage === undefined) {
    try {
      const register = loadLibrary('user32.dll').func(
        'uint32_t __stdcall RegisterWindowMessageW(str16 name)',
      )
      taskbarButtonMessage = register('TaskbarButtonCreated')
    } catch (error) {
      // Showing/restoring the window can still restore its state if the native
      // message hook is unavailable. Icon updates must never interrupt capture.
      console.warn('Could not register the taskbar button message', error)
      taskbarButtonMessage = 0
    }
  }
  return taskbarButtonMessage
}

function image(name: string) {
  let value = images.get(name)
  if (!value) {
    value = nativeImage.createFromPath(join(__dirname, name + '.png'))
    // Older development bundles can start before icons have been regenerated.
    if (value.isEmpty()) value = nativeImage.createFromPath(join(__dirname, 'icon.png'))
    if (!value.isEmpty()) images.set(name, value)
  }
  return value
}

/** An in-memory icon; never writes to the app bundle or installed executable. */
export function applicationIcon({ dark, recording = false }: IconState) {
  // WM_SETICON uses the bitmap at its original size. Supply the small tile
  // drawn for the taskbar instead of a 1024px Dock image.
  if (testBuild && process.platform === 'win32') return image('icon-test-32')
  if (testBuild) return image('icon-test' + (recording ? '-recording' : ''))
  // The Windows recording tile changes color without baking in a second badge.
  // Its single status badge is a taskbar overlay, also used by pinned groups.
  if (recording && process.platform === 'win32') return image('icon-win-recording')
  return image('icon-' + (dark ? 'dark' : 'light') + (recording ? '-recording' : ''))
}

export function trayIcon({ dark, recording = false }: IconState) {
  const mac = process.platform === 'darwin'
  if (testBuild) {
    const icon = image('tray-test' + (recording ? '-recording' : '')).resize({ width: mac ? 18 : 24 })
    icon.setTemplateImage(false)
    return icon
  }
  const icon = image(
    recording ? 'active' : mac ? 'tray' : 'tray-win-' + (dark ? 'dark' : 'light'),
  ).resize({ width: mac ? 18 : 24 })
  icon.setTemplateImage(mac && !recording)
  return icon
}

function updateTaskbarWindow(window: BrowserWindow, state: IconState) {
  if (window.isDestroyed()) return
  let binding = taskbarWindows.get(window)
  if (!binding) {
    // Explorer can use the group's relaunch icon instead of WM_GETICON.
    // Bind both to this channel before the taskbar button is created.
    if (app.isPackaged)
      window.setAppDetails({
        appId,
        appIconPath: join(__dirname, testBuild ? 'icon-test.ico' : 'icon.ico'),
        relaunchCommand: '"' + process.execPath + '"',
        relaunchDisplayName: productName,
      })
    binding = { state }
    taskbarWindows.set(window, binding)
    let pending: ReturnType<typeof setImmediate> | undefined
    const refresh = () => {
      // Let Electron finish its own taskbar initialization first. Read the
      // latest state when this runs: recording can stop before the callback.
      if (pending) return
      pending = setImmediate(() => {
        pending = undefined
        if (!window.isDestroyed()) applyTaskbarIcon(window, binding!.state)
      })
    }
    window.on('show', refresh)
    window.on('restore', refresh)
    window.on('focus', refresh)
    const message = taskbarMessage()
    if (message) window.hookWindowMessage(message, refresh)
    window.once('closed', () => {
      if (pending) clearImmediate(pending)
      taskbarWindows.delete(window)
    })
  }
  binding.state = { ...state }
  applyTaskbarIcon(window, binding.state)
}

function applyTaskbarIcon(window: BrowserWindow, state: IconState) {
  const icon = applicationIcon(state)
  if (!icon.isEmpty()) window.setIcon(icon)
  // Windows may keep the installed shortcut's base icon for pinned groups.
  // SetOverlayIcon is valid once TaskbarButtonCreated has been received and
  // must be repeated after Explorer recreates the button.
  const overlay = state.recording ? image('active').resize({ width: 16 }) : null
  window.setOverlayIcon(overlay, overlay ? t('Идёт запись', 'Recording') : '')
}

export function updateApplicationIcons({
  windows = [],
  ...state
}: IconState & { windows?: readonly BrowserWindow[] }) {
  // Generated assets contrast with the theme on Windows. The Dock tile
  // follows the Mac appearance, including while recording.
  if (process.platform === 'darwin') {
    const icon = applicationIcon({ ...state, dark: !state.dark })
    if (!icon.isEmpty()) app.dock?.setIcon(icon)
  }
  if (process.platform === 'win32') {
    for (const window of windows) updateTaskbarWindow(window, state)
  }
}
