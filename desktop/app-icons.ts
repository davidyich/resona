import { app, nativeImage, type BrowserWindow, type NativeImage } from 'electron'
import { join } from 'node:path'
import { t } from './i18n'

type IconState = { dark: boolean; recording?: boolean }
const images = new Map<string, NativeImage>()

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
  return image('icon-' + (dark ? 'dark' : 'light') + (recording ? '-recording' : ''))
}

export function trayIcon({ dark, recording = false }: IconState) {
  const mac = process.platform === 'darwin'
  const icon = image(
    recording ? 'active' : mac ? 'tray' : 'tray-win-' + (dark ? 'dark' : 'light'),
  ).resize({ width: mac ? 18 : 24 })
  icon.setTemplateImage(mac && !recording)
  return icon
}

export function updateApplicationIcons({
  windows = [],
  ...state
}: IconState & { windows?: readonly BrowserWindow[] }) {
  // Generated assets contrast with the theme on Windows. The Dock tile
  // follows the Mac appearance, including while recording.
  const icon = applicationIcon(process.platform === 'darwin' ? { ...state, dark: !state.dark } : state)
  if (icon.isEmpty()) return
  if (process.platform === 'darwin') app.dock?.setIcon(icon)
  if (process.platform === 'win32') {
    // Pinned taskbar groups can retain the installed shortcut's icon.
    const overlay = state.recording ? image('active').resize({ width: 16 }) : null
    for (const window of windows) {
      if (window.isDestroyed()) continue
      window.setIcon(icon)
      window.setOverlayIcon(overlay, overlay ? t('Идёт запись', 'Recording') : '')
    }
  }
}
