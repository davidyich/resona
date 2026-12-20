import { app, shell, systemPreferences as system } from 'electron'
import { spawn, execFile, type ChildProcessWithoutNullStreams } from 'node:child_process'
import { createInterface } from 'node:readline'
import { join } from 'node:path'
import { keyPrivacyPane, keyProbeIssue, type KeysIssue } from './key-access'
import {
  defaultHandsFreeShortcut,
  nativeCaptureKeys,
  nativeShortcut,
  normalizeDictationShortcut,
  shortcutFromNative,
} from './dictation'

export const mac = process.platform === 'darwin'
const keyPane = mac ? keyPrivacyPane(process.getSystemVersion()) : undefined
let keyAccess: { issue?: KeysIssue } | undefined
let audioAccess: { mic: string; system: string } | undefined

export const helper = (name: string) =>
  join(
    app.isPackaged ? process.resourcesPath : join(app.getAppPath(), 'native'),
    'bin',
    name + (mac ? '' : '.exe'),
  )
export const permissions = () => ({
  mic: mac ? (audioAccess?.mic ?? system.getMediaAccessStatus('microphone')) : 'unknown',
  system: mac ? (audioAccess?.system ?? system.getMediaAccessStatus('screen')) : 'unknown',
  keys: keyAccess ? !keyAccess.issue : !mac || system.isTrustedAccessibilityClient(false),
  keyPane,
  issue: keyAccess?.issue,
})
export async function captureQuery(
  cmd: 'list' | 'microphones' | 'probe' | 'request' | 'access',
  mode = 'both',
  device = '',
) {
  const output = await new Promise<string>((resolve, reject) => {
    execFile(
      helper('capture'),
      cmd === 'list' || cmd === 'microphones' || cmd === 'access'
        ? [cmd]
        : [cmd, mode, '0', ...(device ? [device] : [])],
      { windowsHide: true, timeout: cmd === 'request' ? 120000 : cmd === 'access' ? 3500 : 12000 },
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
  const expected = cmd === 'list' ? 'apps' : cmd === 'probe' || cmd === 'request' ? 'probe' : cmd
  const result = messages.find((x) => x.type === expected)
  if (!result)
    throw Error(messages.find((x) => x.type === 'error')?.message || 'Проверка аудио не завершилась')
  return result
}
// Chromium can keep reporting the decision from before the trip to System Settings.
// Check in a fresh capture helper. A failed launch is not a permission denial.
let audioCheck: Promise<boolean> | undefined
export async function refreshAudioAccess() {
  if (!mac) return false
  return (audioCheck ??= captureQuery('access')
    .then(({ mic, system }) => {
      if (typeof mic !== 'string' || typeof system !== 'boolean') throw Error('Invalid access probe')
      audioAccess = { mic, system: system ? 'granted' : 'denied' }
      return true
    })
    .catch(() => {
      audioAccess = undefined
      return false
    })
    .finally(() => {
      audioCheck = undefined
    }))
}
type Access = 'mic' | 'system' | 'keys'
const pendingAccess = new Map<Access, Promise<void>>()
const prompted = new Set<Access | 'input'>()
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
  if (what !== 'keys') await refreshAudioAccess()
  if (what === 'mic') {
    const status = permissions().mic
    if (status === 'not-determined') await system.askForMediaAccess('microphone')
    else if (status !== 'granted') await openAccessSettings('mic')
  } else if (what === 'system') {
    if (permissions().system === 'granted') return
    // macOS doesn't distinguish "never asked" from "denied" here. Register this
    // installation on its first explicit request, then link directly to the pane.
    if (afterReset || !prompted.has(what)) {
      prompted.add(what)
      await captureQuery('request', 'system')
    } else await openAccessSettings('system')
  } else {
    const issue = await checkKeysAccess('--probe', afterReset)
    if (!issue || issue === 'failed') return
    const service = issue === 'input' ? 'input' : 'keys'
    if (afterReset || !prompted.has(service)) {
      prompted.add(service)
      const response = await checkKeysAccess('--request')
      // macOS may suppress the prompt for a previously registered app.
      // After an explicit repair, show the user the switch they need to enable.
      if (afterReset && response === issue) await openAccessSettings('keys', issue)
    } else await openAccessSettings('keys', issue)
  }
}

function keysIssue(value: string | undefined): KeysIssue {
  return value === 'accessibility' || value === 'input' ? value : 'failed'
}

// A focus event and the permissions panel can request the same check together.
// A real listener reporting its state takes precedence over an older probe.
let keyCheck: Promise<KeysIssue | undefined> | undefined
function checkKeysAccess(mode: '--probe' | '--request', fresh = false) {
  if (keyCheck && mode === '--probe' && !fresh) return keyCheck
  const previous = keyAccess
  const check = new Promise<KeysIssue | undefined>((resolve) => {
    execFile(helper('keys'), [mode], { windowsHide: true, timeout: 3500 }, (error, output) => {
      if (keyCheck !== check || keyAccess !== previous) return resolve(keyAccess?.issue)
      const issue = keyProbeIssue(output, error ? error.code : 0)
      keyAccess = { issue }
      resolve(issue)
    })
  }).finally(() => {
    if (keyCheck === check) keyCheck = undefined
  })
  keyCheck = check
  return check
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
  target(id: number, mode: 'instant' | 'animated' = 'instant') {
    const worker = this.worker
    return (text: string) => {
      if (!worker || this.worker !== worker || !this.ready || worker.stdin.writableNeedDrain) {
        this.callback('miss')
        return
      }
      worker.stdin.write(id + ' ' + mode + ' ' + Buffer.from(text).toString('base64') + '\n')
    }
  }
}

export async function probeKeys(fresh = false): Promise<boolean> {
  return (await checkKeysAccess('--probe', fresh)) === undefined
}
