import { screen, type BrowserWindow } from 'electron'
import { createIndicatorWindow } from './indicator-window'
import type { UiLanguage } from './i18n'
import type { Settings } from './domain'

type Phase = 'transcribing' | 'analyzing'
export type CompactStatus = {
  session: number
  phase: Phase
  percent: number
  language: UiLanguage
  theme: Settings['theme']
  glass: boolean
}

// The accessory has its own bounds and does not reserve space in the recorder.
const width = 96
const height = 40
const overlap = 10 // 9px and 7px shadow insets leave a 6px gap between the pills.

export class CompactProgress {
  private win?: BrowserWindow
  private status?: CompactStatus
  private id = ''
  private session = 0
  private ready = false

  constructor(private cancel: (id: string, phase: Phase) => void) {}

  close() {
    if (this.win && !this.win.isDestroyed()) this.win.destroy()
    this.win = undefined
    this.status = undefined
    this.ready = false
  }

  position() {
    const win = this.win
    if (!win || win.isDestroyed()) return
    const parent = win.getParentWindow()
    if (!parent || parent.isDestroyed()) return
    const bar = parent.getBounds()
    const area = screen.getDisplayMatching(bar).workArea
    const x = Math.round(bar.x + (bar.width - width) / 2)
    const above = bar.y - height + overlap
    const y = above >= area.y ? above : bar.y + bar.height - overlap
    const [oldX, oldY] = win.getPosition()
    if (oldX !== x || oldY !== y) win.setPosition(x, y)
  }

  show(parent: BrowserWindow, id: string, state: Omit<CompactStatus, 'session'>) {
    if (!this.win || this.win.isDestroyed()) {
      this.ready = false
      const win = (this.win = createIndicatorWindow(width, height, parent))
      win.webContents.ipc.on('cancel-job', (event, session: number) => {
        if (win !== this.win || event.senderFrame !== win.webContents.mainFrame) return
        // A click in flight must not stop the next file or the next phase.
        if (this.status && session === this.status.session) this.cancel(this.id, this.status.phase)
      })
      win.once('ready-to-show', () => {
        if (this.win !== win || win.isDestroyed()) return
        this.ready = true
        win.webContents.send('indicator', this.status)
        this.position()
        win.showInactive()
      })
    }
    const pinned = parent.isAlwaysOnTop()
    if (this.win.isAlwaysOnTop() !== pinned) this.win.setAlwaysOnTop(pinned)
    if (this.ready && !this.win.isVisible()) this.win.showInactive()
    const previous = this.status
    if (id !== this.id || previous?.phase !== state.phase) {
      this.session++
      this.id = id
    } else if (
      previous.percent === state.percent &&
      previous.glass === state.glass &&
      previous.theme === state.theme &&
      previous.language === state.language
    )
      return
    this.status = { ...state, session: this.session }
    if (this.ready) this.win.webContents.send('indicator', this.status)
  }
}
