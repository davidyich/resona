import { app, shell, systemPreferences as system } from 'electron'
import { spawn, execFile, type ChildProcessWithoutNullStreams } from 'node:child_process'
import { createInterface } from 'node:readline'
import { join } from 'node:path'
import {
  defaultHandsFreeShortcut,
  nativeCaptureKeys,
  nativeShortcut,
  normalizeDictationShortcut,
  shortcutFromNative,
} from './dictation'

export const mac = process.platform === 'darwin'
export type KeysIssue = 'accessibility' | 'input' | 'failed'
let keyAccess: { issue?: KeysIssue } | undefined

export const helper = (name: string) =>
  join(
    app.isPackaged ? process.resourcesPath : join(app.getAppPath(), 'native'),
    'bin',
    name + (mac ? '' : '.exe'),
  )
export const permissions = () => ({
  mic: mac ? system.getMediaAccessStatus('microphone') : 'unknown',
  system: mac ? system.getMediaAccessStatus('screen') : 'unknown',
  keys: keyAccess ? !keyAccess.issue : !mac || system.isTrustedAccessibilityClient(false),
  issue: keyAccess?.issue,
})
export async function captureQuery(
  cmd: 'list' | 'microphones' | 'probe' | 'request',
  mode = 'both',
  device = '',
) {
  const output = await new Promise<string>((resolve, reject) => {
    execFile(
      helper('capture'),
      cmd === 'list' || cmd === 'microphones' ? [cmd] : [cmd, mode, '0', ...(device ? [device] : [])],
      { windowsHide: true, timeout: cmd === 'request' ? 120000 : 12000 },
      (error, text) => {
        if (error && !text) reject(error)
        else resolve(text)
      },
    )
  })
  const messages = output
    .trim()
    .split('\n')
    .map((s) => JSON.parse(s))
  const result = messages.find(
    (x) => x.type === (cmd === 'list' ? 'apps' : cmd === 'microphones' ? 'microphones' : 'probe'),
  )
  if (!result)
    throw Error(messages.find((x) => x.type === 'error')?.message || 'Проверка аудио не завершилась')
  return result
}
type Access = 'mic' | 'system' | 'keys'
const pendingAccess = new Map<Access, Promise<void>>()
export async function openAccessSettings(what: Access, issue?: KeysIssue) {
  if (!mac) {
    if (what === 'mic') await shell.openExternal('ms-settings:privacy-microphone')
    else if (what === 'system') await shell.openExternal('ms-settings:sound')
    return
  }
  const link = 'x-apple.systempreferences:com.apple.preference.security?Privacy_'
  const sections = {
    mic: 'Microphone',
    system: 'ScreenCapture',
    keys: (issue ?? keyAccess?.issue) === 'input' ? 'ListenEvent' : 'Accessibility',
  }
  await shell.openExternal(link + sections[what])
}
export function request(what: Access, afterReset = false): Promise<void> {
  const pending = pendingAccess.get(what)
  if (pending) return pending
  const operation = requestAccess(what, afterReset).finally(() => pendingAccess.delete(what))
  pendingAccess.set(what, operation)
  return operation
}

async function requestAccess(what: Access, afterReset: boolean) {
  if (!mac) {
    if (what === 'keys') await checkKeysAccess('--probe')
    else await openAccessSettings(what)
    return
  }
  if (what === 'mic') {
    const status = system.getMediaAccessStatus('microphone')
    if (status === 'not-determined') await system.askForMediaAccess('microphone')
    else if (status !== 'granted') await openAccessSettings('mic')
  } else if (what === 'system') {
    const status = system.getMediaAccessStatus('screen')
    // Chromium also reports 'denied' for a fresh screen grant. After an
    // explicit reset we know the capture helper can register via a prompt.
    if (afterReset || status === 'not-determined') await captureQuery('request', 'system')
    else if (status !== 'granted') await openAccessSettings('system')
  } else {
    // AX and Input Monitoring have no public not-determined status. Requesting
    // them may show macOS's Open Settings alert even after an earlier denial.
    // Probe the process that owns the tap, then open the relevant pane directly.
    const issue = await checkKeysAccess(afterReset ? '--request' : '--probe')
    if (!afterReset && issue && issue !== 'failed') await openAccessSettings('keys', issue)
  }
}

function keysIssue(value: string | undefined): KeysIssue {
  return value === 'accessibility' || value === 'input' ? value : 'failed'
}

function checkKeysAccess(mode: '--probe' | '--request') {
  return new Promise<KeysIssue | undefined>((resolve) => {
    execFile(helper('keys'), [mode], { windowsHide: true, timeout: 3500 }, (_error, output) => {
      const [event, value] = output.trim().split(/\s+/)
      const issue = event === 'ready' ? undefined : keysIssue(value)
      keyAccess = { issue }
      resolve(issue)
    })
  })
}

export class Keys {
  private worker?: ChildProcessWithoutNullStreams
  private hotkey?: string
  private handsFreeHotkey?: string
  private captureSerial = 0
  private editing?: {
    id: number
    timer: NodeJS.Timeout
    resolve: (shortcut: string | null) => void
  }
  ready = false
  constructor(private callback: (event: string, id?: number) => void) {}
  get issue() {
    return keyAccess?.issue
  }
  stop() {
    this.hotkey = undefined
    this.cancelCapture()
    this.stopWorker()
  }
  private stopWorker() {
    const worker = this.worker
    this.ready = false
    this.worker = undefined
    if (!worker || worker.exitCode !== null || worker.signalCode !== null) return
    // Let stdin EOF stop the helper, with a fallback if it is stuck in a native call.
    const timeout = setTimeout(() => worker.kill('SIGKILL'), 1500)
    timeout.unref()
    worker.once('close', () => clearTimeout(timeout))
    worker.stdin.end()
  }
  configure(active: boolean, shortcut: string, handsFree = defaultHandsFreeShortcut()) {
    const next = active ? normalizeDictationShortcut(shortcut) : undefined
    if (!next && !this.editing) {
      const wasActive = this.hotkey !== undefined
      this.hotkey = undefined
      this.stopWorker()
      if (wasActive) this.callback('cancel')
      return
    }
    const nextHandsFree = active ? normalizeDictationShortcut(handsFree) : undefined
    const changed = this.hotkey !== next || this.handsFreeHotkey !== nextHandsFree
    this.handsFreeHotkey = nextHandsFree
    this.hotkey = next
    if (!this.worker) this.startWorker()
    else if (changed) this.configureWorker()
  }
  private configureWorker() {
    if (!this.hotkey) {
      this.worker?.stdin.write('listen off\n')
      return
    }
    const { code, mask } = nativeShortcut(this.hotkey, mac)
    const toggle = nativeShortcut(this.handsFreeHotkey ?? defaultHandsFreeShortcut(), mac)
    this.worker?.stdin.write(`listen ${code} ${mask} ${toggle.code} ${toggle.mask}\n`)
  }
  private startWorker() {
    const worker = (this.worker = spawn(helper('keys'), nativeCaptureKeys(mac), { windowsHide: true }))
    let reportedAccess = false
    worker.stdin.on('error', () => {})
    worker.stderr.resume()
    worker.on('error', () => {
      if (this.worker === worker) {
        keyAccess = { issue: 'failed' }
        this.callback('denied')
        this.cancelCapture()
      }
    })
    worker.on('close', () => {
      if (this.worker === worker) {
        if (!reportedAccess || this.ready) keyAccess = { issue: 'failed' }
        this.worker = undefined
        this.ready = false
        this.cancelCapture()
        this.callback('closed')
      }
    })
    createInterface({ input: worker.stdout }).on('line', (line) => {
      if (this.worker !== worker) return
      const [event, id, code, mask] = line.split(' ')
      if (event === 'shortcut') {
        if (Number(id) === this.editing?.id)
          this.finishCapture(shortcutFromNative(Number(code), Number(mask), mac) ?? null)
        return
      }
      if (event === 'ready') {
        reportedAccess = true
        this.ready = true
        keyAccess = {}
      } else if (event === 'denied') {
        reportedAccess = true
        this.ready = false
        keyAccess = { issue: keysIssue(id) }
        this.cancelCapture()
      }
      this.callback(event, Number(id))
    })
    this.configureWorker()
  }
  capture(): Promise<string | null> {
    this.cancelCapture()
    return new Promise((resolve) => {
      const id = ++this.captureSerial
      const timer = setTimeout(() => this.cancelCapture(), 20000)
      this.editing = { id, timer, resolve }
      if (!this.worker) this.startWorker()
      this.worker?.stdin.write(`capture ${id} ${process.pid}\n`)
    })
  }
  private finishCapture(shortcut: string | null) {
    const editing = this.editing
    if (!editing) return
    this.editing = undefined
    clearTimeout(editing.timer)
    if (!this.hotkey) this.stopWorker()
    editing.resolve(shortcut)
  }
  cancelCapture() {
    if (!this.editing) return
    this.worker?.stdin.write('capture off\n')
    this.finishCapture(null)
  }
  target(id: number) {
    const worker = this.worker
    return (text: string) => {
      if (!worker || this.worker !== worker || !this.ready || worker.stdin.writableNeedDrain) {
        this.callback('miss')
        return
      }
      worker.stdin.write(id + ' ' + Buffer.from(text).toString('base64') + '\n')
    }
  }
}

export async function probeKeys(_shortcut?: string): Promise<boolean> {
  return (await checkKeysAccess('--probe')) === undefined
}
