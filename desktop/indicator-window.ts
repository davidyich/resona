import { BrowserWindow } from 'electron'
import { join } from 'node:path'
import { setupCompactMaterial } from './compact-material'

// Both status windows use the same small renderer, isolated from the library.
export function createIndicatorWindow(width: number, height: number, parent?: BrowserWindow) {
  const win = new BrowserWindow({
    width,
    height,
    parent,
    show: false,
    frame: false,
    resizable: false,
    movable: false,
    focusable: false,
    acceptFirstMouse: !!parent,
    ...(!parent && process.platform === 'darwin' ? { type: 'panel' } : {}),
    skipTaskbar: true,
    fullscreenable: false,
    minimizable: false,
    maximizable: false,
    transparent: true,
    hasShadow: false,
    backgroundColor: '#00000000',
    autoHideMenuBar: true,
    webPreferences: {
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      preload: join(__dirname, 'indicator-preload.cjs'),
    },
  })
  setupCompactMaterial(win)
  win.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true, skipTransformProcessType: true })
  win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))
  win.webContents.on('will-navigate', (e) => e.preventDefault())
  win.webContents.on('render-process-gone', () => {
    if (!win.isDestroyed()) win.destroy()
  })
  void win.loadFile(join(__dirname, 'ui', 'indicator.html')).catch(() => {
    if (!win.isDestroyed()) win.destroy()
  })
  return win
}
