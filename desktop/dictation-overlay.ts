import { BrowserWindow, ipcMain, screen } from 'electron'
import { join } from 'node:path'
import { uiLanguage } from './i18n'
import { setupCompactMaterial } from './compact-material'
import type { CaptureState } from './domain'

export type Indicator = {
  session: number
  language: 'ru' | 'en'
  phase: 'starting' | 'recording' | 'paused' | 'processing' | 'done' | 'failed'
  noSpeech?: boolean
  handsFree: boolean
  glass?: boolean
  elapsed: number
  mic: number
  percent: number
}
export type OverlayCommand = 'pause' | 'stop'
const width = 252,
  height = 72

// Only live levels, timing and phase cross this boundary. In particular this
// non-activating window has no access to the vault or the library IPC bridge.
export class DictationOverlay {
  private win?: BrowserWindow
  private loaded = false
  private state?: Indicator
  private session = 0
  private dismiss?: NodeJS.Timeout
  private id = ''
  constructor(
    control: (cmd: OverlayCommand) => void,
    private appearance: () => { glass: boolean } = () => ({ glass: false }),
  ) {
    ipcMain.on('dictation-control', (e, session: number, cmd: OverlayCommand) => {
      if (
        !this.win ||
        this.win.isDestroyed() ||
        e.sender !== this.win.webContents ||
        e.senderFrame !== e.sender.mainFrame ||
        session !== this.state?.session ||
        !['starting', 'recording', 'paused'].includes(this.state.phase)
      )
        return
      if (cmd === 'pause' || cmd === 'stop') control(cmd)
    })
  }
  private open() {
    const win = new BrowserWindow({
      width,
      height,
      show: false,
      frame: false,
      resizable: false,
      movable: false,
      focusable: false,
      ...(process.platform === 'darwin' ? { type: 'panel' } : {}),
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
    this.win = win
    this.loaded = false
    win.setAlwaysOnTop(true, 'screen-saver')
    win.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true, skipTransformProcessType: true })
    win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))
    win.webContents.on('will-navigate', (e) => e.preventDefault())
    win.once('ready-to-show', () => {
      if (win !== this.win) return
      this.loaded = true
      this.send()
    })
    win.webContents.on('render-process-gone', () => {
      if (!win.isDestroyed()) win.destroy()
    })
    void win.loadFile(join(__dirname, 'ui', 'indicator.html')).catch(() => {
      if (!win.isDestroyed()) win.destroy()
    })
    return win
  }
  start(id: string, capture: CaptureState, mini?: BrowserWindow) {
    clearTimeout(this.dismiss)
    this.id = id
    this.state = {
      session: ++this.session,
      language: uiLanguage(),
      phase: 'starting',
      elapsed: 0,
      mic: 0,
      handsFree: capture.handsFree,
      percent: 0,
    }
    const win = this.win && !this.win.isDestroyed() ? this.win : this.open()
    const area = screen.getDisplayNearestPoint(screen.getCursorScreenPoint()).workArea
    const x = Math.round(area.x + (area.width - width) / 2)
    let y = area.y + area.height - height - 8
    if (mini && !mini.isDestroyed() && mini.isVisible()) {
      const bar = mini.getBounds()
      if (bar.x < x + width && bar.x + bar.width > x && bar.y + bar.height > y && bar.y < y + height)
        y = Math.max(area.y, bar.y - height)
    }
    win.setPosition(x, y)
    this.tick(capture)
  }
  private send() {
    if (!this.win || this.win.isDestroyed() || !this.loaded || !this.state) return
    this.win.webContents.send('indicator', { ...this.state, glass: this.appearance().glass })
    if (!this.win.isVisible()) this.win.showInactive()
  }
  tick(capture: CaptureState) {
    if (!this.state || capture.kind !== 'dictation' || this.state.phase === 'processing') return
    const { mic, elapsed, handsFree, paused, starting } = capture
    Object.assign(this.state, {
      mic,
      elapsed,
      handsFree,
      phase: starting ? 'starting' : paused ? 'paused' : 'recording',
    })
    this.send()
  }
  processing(id: string) {
    if (this.id !== id || !this.state) return
    this.state.phase = 'processing'
    this.send()
  }
  progress(progress: Record<string, number>) {
    if (this.state?.phase !== 'processing' || progress[this.id] === undefined) return
    this.state.percent = progress[this.id]
    this.send()
  }
  get processingId() {
    return this.state?.phase === 'processing' ? this.id : undefined
  }
  finish(id: string, ok: boolean, noSpeech = false) {
    if (this.id !== id || !this.state) return
    this.state.phase = ok ? 'done' : 'failed'
    this.state.noSpeech = noSpeech
    this.send()
    this.dismiss = setTimeout(
      () => {
        this.state = undefined
        if (this.win && !this.win.isDestroyed()) this.win.destroy()
        this.win = undefined
      },
      ok ? 950 : 2900,
    )
  }
}
