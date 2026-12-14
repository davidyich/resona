import { execFile } from 'node:child_process'
import { existsSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import {
  defaultDictationShortcut,
  defaultHandsFreeShortcut,
  initialHandsFreeShortcut,
  shortcutsCollide,
  dictationStartsHandsFree,
  initialDictationShortcut,
  normalizeDictationShortcut,
} from './dictation'
import { validTaskStatuses } from './task-status'
import { topicValid, topicEnabled, topicKey, topicKeys } from './objects'
import { Updates, releasesUrl } from './updates'
import { applicationCleanupTarget, modelCleanupTarget } from './uninstall'
import { shutdown as releaseModels } from '../speech/runtime'
import { LibraryIndex } from './retrieval'
import { ask } from './assistant'
import { reviewObjects } from './suggestions'
import { serveLibrary } from './agent-server'
import { isCalendarEvent } from './calendar-recurrence'
import { MeetingKeys } from './shortcuts'
import { mergeProviderPreferences, publicSettings, validProviderPreferences } from './provider-settings'
import {
  isDefaultSummaryPrompt,
  locale,
  setUiLanguage,
  summaryPromptFor,
  t,
  translateMessage,
} from './i18n'
import {
  app,
  BrowserWindow,
  clipboard,
  dialog,
  ipcMain,
  Menu,
  nativeImage,
  nativeTheme,
  Notification,
  protocol,
  powerSaveBlocker,
  safeStorage,
  screen,
  shell,
  Tray,
} from 'electron'
import { release } from 'node:os'
import { dirname, join } from 'node:path'
import { ImportQueue, audioExtensions, videoExtensions } from './imports'
import { KeyStoreUnavailable, PasswordError, Vault } from './vault'
import { captureQuery, permissions, request, Keys, helper, mac, probeKeys } from './system'
import {
  entry,
  validSectionOrder,
  accents,
  normalizeAccent,
  type BootState,
  type Command,
  type Kind,
  type Model,
  type Snapshot,
  type WindowState,
  type Settings,
} from './domain'
import { audioResponse, Recorder } from './media'
import { validateVocabulary } from './vocabulary'
import { DictationDraft, vocabularySample } from './recognize'
import { Jobs, errorText, noSpeechMessage } from './processing'
import { Summaries, validateSchedules } from './summaries'
import { checkProvider, rewrite, daySummary } from './analysis'
import { checkCleanup } from './dictation-cleanup'
import { checkVoice } from './voice-check'
import { checkConnection, synchronize } from '../sync'
import { DictationOverlay } from './dictation-overlay'
import { closeSpeech, installModel, listModels, warmDictation } from '../speech'
import { resolveModel } from '../speech/models'

app.setName('Resona')
protocol.registerSchemesAsPrivileged([
  {
    scheme: 'resona-audio',
    privileges: { standard: true, secure: true, stream: true, supportFetchAPI: true },
  },
])
const initialShortcut = defaultDictationShortcut()
if (process.argv.includes('--diagnose-dictation')) {
  void app.whenReady().then(async () => {
    const hook = await probeKeys(initialShortcut)
    process.stdout.write(
      JSON.stringify({ version: app.getVersion(), ...permissions(), hook }) + '\n',
      () => app.exit(),
    )
  })
} else if (!app.requestSingleInstanceLock()) {
  app.quit()
} else {
  app.on('second-instance', () => showLibrary())
  app
    .whenReady()
    .then(startup)
    .catch((err) => {
      if (library && !library.isDestroyed()) {
        startupError = errorText(err)
        library.webContents.send('boot', bootState())
        library.show()
      } else {
        dialog.showErrorBox('Resona', errorText(err))
        app.exit(1)
      }
    })
}
let startupError = ''
let bootPhase: BootState['phase'] = 'opening'
let unlocking = false
let openingProtection: Snapshot['libraryProtection'] = 'plain'
let changingProtection: Promise<void> | undefined
const waitForConversion = () =>
  Error(t('Дождитесь окончания преобразования библиотеки.', 'Wait for library conversion to finish.'))
type SetupChoice = {
  language: Settings['uiLanguage']
  skip: boolean
  hotkey?: string
  handsFreeHotkey?: string
  micId?: string
}
let pendingSetup: SetupChoice | undefined
let setupMicId: string | undefined
let setupHotkey: string | undefined
let setupHandsFreeHotkey: string | undefined
const setupKeys = new Keys(() => {})
let openingLanguage: Settings['uiLanguage'] = 'en'
let summaries: Summaries | undefined
let summarizing = false
let setupAccess = process.argv.includes('--setup-access')
function rememberInstall(language: Settings['uiLanguage'], pendingAccess = false) {
  // The installation marker is available before the library is opened.
  writeFileSync(
    join(app.getPath('userData'), 'installation.json'),
    JSON.stringify({
      // This marker belongs to the user installation and survives app updates.
      version: 1,
      ...(pendingAccess && setupMicId !== undefined ? { micId: setupMicId } : {}),
      language,
      pendingAccess,
      ...(pendingAccess && setupHotkey ? { hotkey: setupHotkey } : {}),
      ...(pendingAccess && setupHandsFreeHotkey ? { handsFreeHotkey: setupHandsFreeHotkey } : {}),
    }),
    { mode: 0o600 },
  )
}
let keyProbeReady = false
let editingMeetingKey = false
let cleaningModels = false
let selectedMode: 'library' | 'mini' = 'library'
function notifyAccess() {
  if (bootPhase !== 'opening') broadcast('boot', bootState())
}
async function checkSetupKeys() {
  keyProbeReady = await probeKeys(initialShortcut)
  notifyAccess()
}
let library: BrowserWindow,
  mini: BrowserWindow | undefined,
  tray: Tray,
  vault: Vault,
  jobs: Jobs,
  imports: ImportQueue,
  keys: Keys,
  dir: string
let recorder: Recorder | undefined,
  quitting = false,
  syncing = false,
  syncText = '',
  syncFailed = false,
  checkingVoice = false,
  notice = ''
let lastSync: Snapshot['lastSync']
let models: Snapshot['models'] = []
const downloads: Snapshot['downloads'] = {}
const downloadSpeeds: NonNullable<Snapshot['downloadSpeeds']> = {}
const transfers = new Map<Model, { controller: AbortController; done: Promise<void> }>()
const outsideApplications = mac && app.isPackaged && !process.execPath.startsWith('/Applications/')
const verified = { mic: false, system: false }
const signal = { mic: false, system: false }
let input: Snapshot['input'] = { pid: 0, name: 'Весь компьютер', mic: true }
let recordMode: Snapshot['recordMode'] = 'meeting'

function bootState(): BootState {
  if (bootPhase === 'opening' || startupError)
    return {
      phase: 'opening',
      error: startupError,
      language: openingLanguage,
      mac,
      libraryProtection: openingProtection,
    }
  const access = permissions()
  return {
    phase: bootPhase,
    resumeAccess: setupAccess,
    language: openingLanguage,
    mac,
    outsideApplications,
    permissions: { ...access, hook: access.keys && keyProbeReady },
    prefs: {
      hotkey: setupHotkey ?? initialShortcut,
      handsFreeHotkey: setupHandsFreeHotkey ?? defaultHandsFreeShortcut(),
      micId: setupMicId ?? '',
    },
    verified,
    signal,
  }
}

async function checkAudio(micId: string) {
  verified.mic = verified.system = signal.mic = signal.system = false
  if (jobs) update()
  else broadcast('boot', bootState())
  const result = await captureQuery('probe', 'both', micId)
  verified.mic = micId === (vault?.prefs.micId ?? setupMicId ?? '') && !!result.mic
  verified.system = !!result.system
  signal.mic = verified.mic && !!result.micSignal
  signal.system = verified.system && !!result.systemSignal
}

function snapshot(compact = false): Snapshot {
  const entries = compact ? [] : vault.all()
  return {
    ...windowState(compact),
    entries,
    media: entries.filter((e) => vault.available(e.id)).map((e) => e.id),
  }
}
function windowState(compact = false): WindowState {
  const { prefs, keys: savedKeys } = publicSettings(vault.prefs)
  return {
    recordMode,
    input,
    prefs: compact ? { ...prefs, events: [], vocabulary: [], summaryPrompt: '' } : prefs,
    keys: savedKeys,
    libraryProtection: vault.libraryProtection,
    markdownError: vault.markdownError,
    active: recorder?.state ?? null,
    permissions: { ...permissions(), hook: keys.ready && vault.prefs.listen, issue: keys.issue },
    verified,
    signal,
    mac,
    outsideApplications,
    canUninstall:
      mac &&
      app.isPackaged &&
      !outsideApplications &&
      dirname(dirname(dirname(app.getPath('exe')))) === '/Applications/Resona.app',
    models,
    downloads,
    downloadSpeeds,
    syncing,
    syncText,
    setupAccess,
    lastSync,
    syncFailed,
    notice,
    imports: imports.status,
    queue: [...jobs.transcribing],
    progress: jobs.progress,
    summarizing,
    analyzing: [...jobs.analyzing],
  }
}
function broadcast(channel: string, data: unknown) {
  for (const win of [library, mini])
    if (win && !win.isDestroyed() && win.isVisible()) win.webContents.send(channel, data)
}
const overlay = new DictationOverlay((cmd) => {
  if (recorder?.state.kind === 'dictation')
    void command({ op: cmd }).catch((err) => alertUser(errorText(err)))
})
let awake: number | undefined
let reminderWindow = false
// Large imports can change stages many times within a frame. Avoid cloning
// the entire library for every intermediate stage of a short file.
let refreshTimer: NodeJS.Timeout | undefined
function refreshImport() {
  if (!imports?.busy || imports.status?.phase === 'stopping') return update()
  refreshTimer ??= setTimeout(update, 100)
}
let sentRevision: number | undefined
function update() {
  clearTimeout(refreshTimer)
  refreshTimer = undefined
  const pending = overlay.processingId
  if (pending && !jobs.transcribing.has(pending)) {
    const { status, message } = vault.get(pending)
    overlay.finish(pending, status === 'ready', message === noSpeechMessage)
  }
  const working = !!recorder || !!jobs?.transcribing.size || imports?.busy
  if (working && awake === undefined) awake = powerSaveBlocker.start('prevent-app-suspension')
  if (!working && awake !== undefined) {
    powerSaveBlocker.stop(awake)
    awake = undefined
  }
  if (library && !library.isDestroyed() && library.isVisible()) {
    // Startup, explicit snapshots and showing a hidden window always send a complete state.
    library.webContents.send('state', sentRevision === vault.revision ? windowState() : snapshot())
    sentRevision = vault.revision
  }
  if (mini && !mini.isDestroyed() && mini.isVisible()) mini.webContents.send('state', snapshot(true))
}
// Keep the full renderer mounted so a draft, scroll position or selection survives collapse.
const bar = { width: 362, height: 76 }
let miniReady = false
let pendingMini: 'active' | 'inactive' | undefined
let collapsedBounds: Electron.Rectangle | undefined
function fit(bounds: Electron.Rectangle) {
  const area = screen.getDisplayMatching(bounds).workArea
  const x = Math.max(area.x, Math.min(bounds.x, area.x + area.width - bounds.width))
  const y = Math.max(area.y, Math.min(bounds.y, area.y + area.height - bounds.height))
  return { ...bounds, x, y }
}
function resizeMini(expanded: boolean) {
  if (!mini || mini.isDestroyed()) return
  if (expanded) {
    if (!mini.isVisible() || collapsedBounds) return
    collapsedBounds = mini.getBounds()
    const area = screen.getDisplayMatching(collapsedBounds).workArea
    const height = 368
    const spaceAbove = collapsedBounds.y - area.y
    const spaceBelow = area.height - spaceAbove - bar.height
    const below = spaceAbove < height - bar.height && spaceBelow > spaceAbove
    const y = collapsedBounds.y + (below ? 0 : bar.height - height)
    mini.setBounds(fit({ ...collapsedBounds, height, y }))
    return below ? 'below' : 'above'
  } else if (collapsedBounds) {
    mini.setBounds(fit(collapsedBounds))
    collapsedBounds = undefined
  }
}
function hideMini() {
  pendingMini = undefined
  reminderWindow = false
  if (!mini || mini.isDestroyed()) return
  mini.hide()
  resizeMini(false)
}
function showLibrary() {
  if (!library || library.isDestroyed()) return
  selectedMode = 'library'
  hideMini()
  if (library.isMinimized()) library.restore()
  library.show()
  library.focus()
}
function revealMini() {
  if (!pendingMini || !miniReady || !mini || mini.isDestroyed()) return
  const inactive = pendingMini === 'inactive'
  pendingMini = undefined
  if (inactive && library.isVisible() && !library.isMinimized()) return
  library.hide()
  if (inactive) mini.showInactive()
  else mini.show()
}
function showMini(inactive = false) {
  if (!jobs || !setupComplete()) {
    if (!inactive) showLibrary()
    return
  }
  if (!inactive) {
    selectedMode = 'mini'
    reminderWindow = false
  }
  pendingMini = inactive ? 'inactive' : 'active'
  if (!mini || mini.isDestroyed()) {
    miniReady = false
    collapsedBounds = undefined
    mini = buildWindow(true)
    setMaterial(mini, vault.prefs.glass)
    const { x, y, width, height } = screen.getDisplayMatching(library.getBounds()).workArea
    mini.setBounds(
      fit({ ...bar, x: x + Math.round((width - bar.width) / 2), y: y + height - bar.height - 18 }),
    )
    mini.once('ready-to-show', () => {
      miniReady = true
      revealMini()
    })
  } else {
    if (!mini.isVisible()) mini.setBounds(fit(mini.getBounds()))
    revealMini()
  }
}
function alertUser(message: string) {
  notice = message
  update()
  if (!library?.isFocused() && Notification.isSupported())
    new Notification({ title: 'Resona', body: translateMessage(message) }).show()
}
const shortcuts = new MeetingKeys((action) => {
  if (action === 'start') {
    if (recorder || !setupComplete()) return
    void command({
      op: 'start',
      kind: 'meeting',
      pid: input.pid,
      source: input.name,
      mic: input.mic,
      apps: input.apps,
    })
      .then(() => {
        if (!library.isFocused()) showMini(true)
      })
      .catch((error) => alertUser(errorText(error)))
    return
  }
  if (recorder?.state.kind === 'meeting')
    void command({ op: action }).catch((error) => alertUser(errorText(error)))
})
const index = new LibraryIndex()
let stopCLI: (() => void) | undefined
function configureCLI() {
  if (!vault.prefs.cliEnabled || !setupComplete()) {
    stopCLI?.()
    stopCLI = undefined
  } else if (!stopCLI) {
    stopCLI = serveLibrary(app.getPath('userData'), vault, index, (err) => {
      stopCLI = undefined
      alertUser(t('Не удалось запустить CLI. ', 'Could not start CLI. ') + err.message)
    })
  }
}
function setupComplete() {
  return vault.prefs.onboarded && vault.prefs.modelsReviewed
}

function configureKeys() {
  keys.configure(
    !cleaningModels && !editingMeetingKey && vault.prefs.listen && setupComplete(),
    vault.prefs.hotkey,
    vault.prefs.handsFreeHotkey,
  )
}
function setMaterial(win: BrowserWindow, glass: boolean) {
  if (mac) {
    win.setVibrancy(glass ? 'under-window' : null)
    win.setBackgroundColor('#00000000')
  } else {
    const acrylic = Number(release().split('.')[2]) >= 22621
    if (acrylic) win.setBackgroundMaterial(glass ? 'acrylic' : 'none')
    win.setBackgroundColor(
      win === mini || (glass && acrylic)
        ? '#00000000'
        : nativeTheme.shouldUseDarkColors
          ? '#101010'
          : '#ffffff',
    )
  }
}
function buildWindow(compact: boolean) {
  const win = new BrowserWindow({
    width: compact ? bar.width : 1030,
    height: compact ? bar.height : 748,
    minWidth: compact ? bar.width : 560,
    minHeight: compact ? bar.height : 410,
    frame: false,
    show: false,
    title: 'Resona',
    backgroundColor:
      compact || mac ? '#00000000' : nativeTheme.shouldUseDarkColors ? '#101010' : '#ffffff',
    ...(compact
      ? {
          resizable: false,
          transparent: true,
          ...(mac ? { visualEffectState: 'active' as const } : {}),
          alwaysOnTop: vault.prefs.pinned,
          skipTaskbar: true,
          hasShadow: false,
          fullscreenable: false,
        }
      : {
          autoHideMenuBar: true,
          ...(mac ? { vibrancy: 'under-window' as const, visualEffectState: 'active' as const } : {}),
        }),
    webPreferences: {
      preload: join(__dirname, 'preload.cjs'),
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
      spellcheck: false,
    },
  })
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (
      !compact &&
      ['https://github.com/new', 'https://github.com/settings/personal-access-tokens/new'].includes(url)
    )
      void shell.openExternal(url).catch((err) => alertUser(errorText(err)))
    return { action: 'deny' }
  })
  win.webContents.on('will-navigate', (e) => e.preventDefault())
  if (!compact) {
    const stopEditing = () => {
      keys?.cancelCapture()
      if (editingMeetingKey) {
        editingMeetingKey = false
        configureKeys()
        try {
          shortcuts.capture(false, vault.prefs)
        } catch (error) {
          alertUser(errorText(error))
        }
      }
    }
    win.on('blur', stopEditing)
    win.webContents.on('render-process-gone', stopEditing)
  }
  win.on('show', () => {
    if (jobs) win.webContents.send('state', snapshot(compact))
  })
  win.on('close', (e) => {
    if (!jobs) {
      app.exit()
      return
    }
    if (!quitting) {
      e.preventDefault()
      if (compact) hideMini()
      else win.hide()
    }
  })
  if (compact)
    win.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true, skipTransformProcessType: true })
  else
    win.on('focus', () => {
      if (keys) {
        configureKeys()
        update()
      } else if (bootPhase !== 'opening') void checkSetupKeys()
    })
  void win.loadFile(join(__dirname, 'ui', 'index.html'), { hash: compact ? 'mini' : 'library' })
  return win
}
function hideWindows() {
  hideMini()
  library.hide()
}
function toggleWindows() {
  if (pendingMini || mini?.isVisible() || (library.isVisible() && !library.isMinimized())) hideWindows()
  else if (selectedMode === 'mini') showMini()
  else showLibrary()
}

function showSupport(page: 'help' | 'updates') {
  showLibrary()
  library.webContents.send('support', page)
}
const updates = new Updates(
  app.getVersion(),
  mac ? 'dmg' : existsSync(join(process.execPath, '..', 'Uninstall Resona.exe')) ? 'exe' : 'zip',
  (state) => {
    if (!library.isDestroyed()) library.webContents.send('updates', state)
  },
)
async function updateCommand(cmd: Extract<Command, { op: 'updates' }>) {
  switch (cmd.action) {
    case 'status':
      return updates.state
    case 'forget':
      return updates.forget()
    case 'check':
      return updates.check()
    case 'cancel':
      return updates.cancel()
    case 'download':
      return updates.download(app.getPath('downloads'))
    case 'releases':
      return shell.openExternal(
        releasesUrl + (updates.state.latest ? '/tag/v' + updates.state.latest : ''),
      )
    case 'open':
      return updates.open(async (file) => {
        if (recorder || jobs.busy || syncing || imports?.busy || checkingVoice || transfers.size)
          throw Error(
            t(
              'Дождитесь окончания записи и обработки.',
              'Wait for recording and processing to finish.',
            ),
          )
        if (!library.isFocused()) throw Error(t('Вернитесь в Resona.', 'Return to Resona.'))
        const error = await shell.openPath(file)
        if (error)
          throw Error(
            t(
              'Не удалось открыть пакет. Проверьте папку «Загрузки».',
              'Could not open the package. Check Downloads.',
            ),
          )
        if (!recorder && !jobs.busy && !syncing && !imports?.busy && !checkingVoice && !transfers.size)
          app.quit()
      })
  }
}
function trayCommand(cmd: Command) {
  void command(cmd)
    .then(() => {
      if (cmd.op === 'start' && !library.isFocused()) showMini(true)
    })
    .catch((e) => alertUser(errorText(e)))
}
function trayStatus() {
  const active = recorder?.state
  const icon = nativeImage
    .createFromPath(join(__dirname, active ? 'active.png' : mac ? 'tray.png' : 'tray-win.png'))
    .resize({ width: mac ? 18 : 24 })
  if (mac && !active) icon.setTemplateImage(true)
  if (!tray) {
    tray = new Tray(icon)
    tray.on('click', toggleWindows)
  } else tray.setImage(icon)
  tray.setToolTip(
    !active
      ? 'Resona'
      : active.paused
        ? t('Resona · Пауза', 'Resona · Paused')
        : t('Resona · Идёт запись', 'Resona · Recording'),
  )
  const actions: Electron.MenuItemConstructorOptions[] = active
    ? [
        {
          label: active.paused ? t('Продолжить запись', 'Resume recording') : t('Пауза', 'Pause'),
          click: () => trayCommand({ op: 'pause' }),
        },
        { label: t('Завершить запись', 'Stop recording'), click: () => trayCommand({ op: 'stop' }) },
      ]
    : [
        {
          label: t('Записать встречу', 'Record meeting'),
          enabled: setupComplete(),
          click: () =>
            trayCommand({
              op: 'start',
              kind: 'meeting',
              pid: input.pid,
              mic: input.mic,
              apps: input.apps,
              source: input.name,
            }),
        },
        {
          label: t('Голосовая заметка', 'Record voice note'),
          enabled: setupComplete(),
          click: () =>
            trayCommand({ op: 'start', kind: 'note', mic: true, pid: 0, source: 'Микрофон' }),
        },
      ]
  const menu = Menu.buildFromTemplate([
    ...actions,
    {
      label: t('Импорт аудио…', 'Import audio…'),
      enabled: setupComplete(),
      click: () => {
        showLibrary()
        trayCommand({ op: 'import' })
      },
    },
    { type: 'separator' },
    { label: t('Открыть библиотеку', 'Open library'), click: showLibrary },
    {
      label: t('Компактная панель', 'Compact bar'),
      enabled: setupComplete(),
      click: () => showMini(),
    },
    {
      label: t('Открыть папку записей', 'Open recordings folder'),
      click: () =>
        void shell.openPath(vault.root).then((err) => {
          if (err) alertUser(err)
        }),
    },
    {
      label: t('Помощь по Resona', 'Resona help'),
      enabled: setupComplete(),
      click: () => showSupport('help'),
    },
    {
      label: t('Проверить обновления…', 'Check for updates…'),
      enabled: setupComplete(),
      click: () => showSupport('updates'),
    },
    { type: 'separator' },
    { label: t('Скрыть все окна', 'Hide all windows'), click: hideWindows },
    { label: t('Выйти из Resona', 'Quit Resona'), click: () => app.quit() },
  ])
  if (mac) {
    tray.removeAllListeners('right-click')
    tray.on('right-click', () => tray.popUpContextMenu(menu))
  } else tray.setContextMenu(menu)
}
function begin(kind: Kind, pid: number | number[] = 0, mic = true, source = '', target?: number) {
  if (changingProtection) throw waitForConversion()
  if (cleaningModels) throw Error(t('Дождитесь удаления моделей.', 'Wait for model cleanup to finish.'))
  if (recorder) throw Error('Сначала завершите текущую запись')
  if (checkingVoice)
    throw Error(t('Дождитесь окончания проверки звука.', 'Wait for the sound check to finish.'))
  const pids = Array.isArray(pid) ? pid : [pid]
  if (
    !pids.length ||
    pids.some((p) => !Number.isInteger(p) || p < (Array.isArray(pid) ? 1 : 0) || p > 0x7fffffff)
  )
    throw Error('Выберите источник звука')
  if (mac && (mic || kind !== 'meeting') && permissions().mic !== 'granted' && !verified.mic)
    throw Error('Разрешите микрофон в разделе «Доступ»')
  if (kind === 'meeting' && mac && permissions().system !== 'granted' && !verified.system)
    throw Error('Разрешите системный звук в разделе «Доступ»')
  if (kind === 'dictation' && !models.some((m) => m.id === vault.prefs.dictation && m.installed))
    throw Error('Скачайте модель диктовки в настройках голоса')
  const title = {
    meeting: t('Встреча', 'Meeting'),
    note: t('Голосовая заметка', 'Voice note'),
    dictation: t('Диктовка', 'Dictation'),
  }[kind]
  const item = vault.put({ ...entry(kind, title, source), titleSource: 'default' })
  const insert = target ? keys.target(target) : undefined
  const draft = kind === 'dictation' ? new DictationDraft(vault, vault.prefs, dir) : undefined
  const current = (recorder = new Recorder(
    helper('capture'),
    vault,
    item,
    pid,
    mic,
    (state) => {
      broadcast('level', state)
      overlay.tick(state)
    },
    () => {
      if ((!library.isVisible() || library.isMinimized()) && !mini?.isVisible()) {
        reminderWindow = true
        showMini(true)
      } else if (!library.isFocused() && !mini?.isFocused() && Notification.isSupported()) {
        const notification = new Notification({
          title: t('Продолжать запись встречи?', 'Keep recording this meeting?'),
          body: t(
            'Давно нет звука. Откройте Resona, чтобы продолжить или сохранить встречу.',
            'No sound detected for a while. Open Resona to continue or save your meeting.',
          ),
        })
        notification.on('click', () => (mini?.isVisible() ? showMini() : showLibrary()))
        notification.show()
      }
      update()
    },
    draft && ((item) => draft.saved(item)),
  ))
  if (kind === 'dictation') {
    current.state.handsFree = dictationStartsHandsFree(mac, target)
    void warmDictation(dir, vault.prefs.dictation).catch(() => {})
    // A window manager refusing the overlay must not interrupt capture.
    try {
      overlay.start(item.id, current.state, mini)
    } catch (err) {
      console.warn(errorText(err))
    }
  }
  trayStatus()
  update()
  current.done
    .then(() => {
      if (kind === 'dictation') overlay.processing(item.id)
      jobs.afterCapture(item.id, insert, draft)
    })
    .catch((error) => {
      const message = errorText(error)
      overlay.finish(item.id, false)
      if (vault.get(item.id).tracks.length) vault.update(item.id, { message, status: 'failed' })
      else vault.remove(item.id)
      alertUser(message)
    })
    .finally(() => {
      recorder = undefined
      if (reminderWindow) hideMini()
      trayStatus()
      update()
    })
}
function keyEvent(event: string, id?: number) {
  try {
    if (event === 'miss')
      alertUser('Фокус изменился или вставка недоступна. Текст сохранён в диктовках.')
    else if (event === 'denied' && vault.prefs.listen && setupComplete())
      alertUser(
        keys.issue === 'input'
          ? t(
              'Разрешите мониторинг ввода в настройках доступа.',
              'Allow Input Monitoring in Access settings.',
            )
          : keys.issue === 'failed'
            ? t(
                'Клавиши не запустились. Повторите проверку в разделе «Доступ».',
                'Shortcut unavailable. Retry the check in Access.',
              )
            : t(
                'Для глобальной диктовки разрешите универсальный доступ в разделе «Доступ».',
                'Allow Accessibility in Access to dictate in other apps.',
              ),
      )
    else if (event === 'down' || event === 'toggle') {
      if (recorder?.state.kind === 'dictation') {
        if (recorder.state.handsFree) recorder.stop()
        else if (event === 'toggle') recorder.state.handsFree = true
      } else if (!recorder) {
        begin('dictation', 0, true, 'Микрофон', id)
        if (event === 'toggle' && recorder) (recorder as Recorder).state.handsFree = true
      }
    } else if (recorder?.state.kind === 'dictation') {
      if (event === 'cancel' || event === 'closed' || (event === 'up' && !recorder.state.handsFree))
        recorder.stop()
    }
    update()
  } catch (err) {
    alertUser(errorText(err))
  }
}
async function importFile(kind: 'meeting' | 'note' = 'meeting', dropped?: string[]) {
  let paths = dropped
  if (!paths) {
    const result = await dialog.showOpenDialog(library, {
      title: t('Импорт аудио', 'Import audio'),
      filters: [
        {
          name: t('Аудиофайлы и голосовые сообщения', 'Audio files and voice messages'),
          extensions: audioExtensions,
        },
        {
          name: t('Видео со звуком', 'Video with audio'),
          extensions: videoExtensions,
        },
        { name: t('Все файлы', 'All files'), extensions: ['*'] },
      ],
      properties: ['openFile', 'multiSelections'],
    })
    if (result.canceled) return
    paths = result.filePaths
  }
  return imports.add(paths, kind)
}
const connection = (p: Settings) => ({
  repo: p.repo,
  audio: p.audio,
  encrypted: p.encrypted,
  passphrase: p.keys.passphrase,
  token: p.keys.token,
})
async function sync(auto = false, setup?: Extract<Command, { op: 'connectSync' }>) {
  if (syncing || changingProtection) return false
  if (setup && !setupComplete()) return false
  if (jobs.busy || recorder || imports?.busy) {
    if (auto) return
    throw Error('Дождитесь окончания записи и обработки')
  }
  syncing = true
  syncFailed = false
  syncText = 'Подключаемся к GitHub'
  update()
  const options = setup
    ? {
        repo: setup.repo.trim(),
        token: setup.token.trim(),
        encrypted: setup.encrypted,
        audio: setup.audio,
        passphrase: setup.encrypted ? setup.passphrase : '',
      }
    : connection(vault.prefs)
  try {
    const store = vault.store()
    const { pulled, pushed } = await synchronize(
      options,
      {
        ...store,
        list: async () =>
          (await store.list()).filter(
            (e) => !['recording', 'importing', 'processing'].includes(String(e.status)),
          ),
      },
      (message) => {
        syncText = message
        update()
      },
      setup ? (setup.existing ? 'existing' : 'new') : undefined,
    )
    if (setup) {
      // Only commit credentials after the private repo and its archive have been verified.
      vault.settings({
        ...vault.prefs,
        repo: options.repo,
        encrypted: options.encrypted,
        audio: options.audio,
        autoSync: setup.autoSync,
        keys: { ...vault.prefs.keys, token: options.token, passphrase: options.passphrase },
      })
      configureKeys()
      configureCLI()
      trayStatus()
    }
    lastSync = { pulled, pushed, time: Date.now() }
    syncText =
      'Получено ' +
      pulled +
      ' · отправлено ' +
      pushed +
      ' · ' +
      new Date().toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' })
    return true
  } catch (error) {
    syncFailed = true
    syncText = errorText(error)
    if (!auto) throw error
  } finally {
    syncing = false
    update()
  }
}
async function command(cmd: Command) {
  if (cleaningModels && cmd.op !== 'snapshot')
    throw Error(t('Дождитесь удаления моделей.', 'Wait for model cleanup to finish.'))
  switch (cmd.op) {
    case 'library':
      showLibrary()
      if (cmd.access) library.webContents.send('openAccess')
      return
    case 'expand':
      return resizeMini(cmd.active)
    case 'recordMode':
      if (cmd.value !== 'meeting' && cmd.value !== 'note') return
      recordMode = cmd.value
      break
    case 'libraryEncryption': {
      if (typeof cmd.enabled !== 'boolean') return false
      if (
        recorder ||
        jobs.busy ||
        syncing ||
        imports?.busy ||
        summarizing ||
        checkingVoice ||
        transfers.size
      )
        throw Error(
          t(
            'Дождитесь завершения записи, обработки и синхронизации.',
            'Wait for recording, processing and sync to finish.',
          ),
        )
      changingProtection = vault.setEncryption(cmd.enabled)
      try {
        await changingProtection
        return true
      } finally {
        changingProtection = undefined
        update()
      }
    }
    case 'openObjectsFolder': {
      if (!vault.prefs.markdownObjects) return false
      const error = await shell.openPath(vault.objectsFolder)
      if (error) throw Error(error)
      return true
    }
    case 'summary': {
      const data = await daySummary(
        vault.prefs,
        vault.all().filter((e) => !e.objectRecord),
        cmd.day,
        cmd.ai,
      )
      const note = vault.put({
        ...entry('note', data.title, cmd.ai ? 'Выжимка с ИИ' : 'Выжимка за день'),
        dayKey: cmd.day,
        notes: data.notes,
        summarySources: data.summarySources,
        status: 'ready',
      })
      update()
      return note.id
    }
    case 'mini':
      showMini()
      return
    case 'microphone':
      return command({ op: 'settings', prefs: { micId: cmd.id } })
    case 'microphones':
      return (await captureQuery('microphones')).devices
    case 'apps':
      return (await captureQuery('list')).apps
    case 'access': {
      await request(cmd.what)
      if (cmd.what === 'keys') configureKeys()
      break
    }
    case 'permissions':
      configureKeys()
      break
    case 'dictationShortcut':
      return command({
        op: 'settings',
        prefs: cmd.mode === 'handsFree' ? { handsFreeHotkey: cmd.value } : { hotkey: cmd.value },
      })
    case 'check': {
      if (recorder) throw Error('Проверка доступна после остановки записи')
      configureKeys()
      await checkAudio(vault.prefs.micId)
      break
    }
    case 'dismiss':
      notice = ''
      break
    case 'keyboardSettings':
      if (mac)
        await shell.openExternal('x-apple.systempreferences:com.apple.Keyboard-Settings.extension')
      return
    case 'vocabularySample':
      if (checkingVoice || jobs.transcribing.size || recorder)
        throw Error(
          t(
            'Дождитесь завершения записи или расшифровки.',
            'Wait for recording or transcription to finish.',
          ),
        )
      if (!['ru', 'en'].includes(cmd.language)) throw Error('Invalid language')
      checkingVoice = true
      try {
        return await vocabularySample(helper('capture'), dir, vault.prefs, cmd.language)
      } finally {
        checkingVoice = false
      }
    case 'dictate':
      begin('dictation', 0, true, 'Микрофон')
      return
    case 'captureDictation':
      if (!library.isFocused() || recorder?.state.kind === 'dictation') return null
      shortcuts.capture(true, vault.prefs)
      try {
        return await keys.capture()
      } finally {
        if (!quitting && !editingMeetingKey) shortcuts.capture(false, vault.prefs)
      }
    case 'cancelDictationCapture':
      keys.cancelCapture()
      return
    case 'captureKeys':
      if (cmd.active && (!library.isFocused() || recorder?.state.kind === 'dictation')) return
      editingMeetingKey = cmd.active
      configureKeys()
      shortcuts.capture(cmd.active, vault.prefs)
      return
    case 'copyLibraryPassword':
    case 'copyPhrase': {
      const phrase =
        cmd.op === 'copyLibraryPassword'
          ? vault.recoveryPassword()
          : (cmd.value ?? vault.prefs.keys.passphrase)
      if (!phrase) throw Error('Сначала создайте или введите ключ')
      await clipboard.writeText(phrase)
      setTimeout(() => {
        void clipboard
          .readText()
          .then((value) => {
            if (value === phrase) return clipboard.clear()
          })
          .catch(() => {})
      }, 60000).unref()
      return true
    }
    case 'probe': {
      const p: Settings = {
        ...mergeProviderPreferences(vault.prefs, cmd.prefs),
        keys: { ...vault.prefs.keys, ...cmd.keys },
      }
      try {
        if (cmd.target === 'github') return { ok: true, message: await checkConnection(connection(p)) }
        if (cmd.target === 'cleanup') return { ok: true, message: await checkCleanup(p) }
        if (cmd.target === 'provider') return { ok: true, message: await checkProvider(p) }
        if (cmd.target === 'assistant')
          return {
            ok: true,
            message: await checkProvider({
              ...p,
              provider: p.assistantProvider,
              effort: p.assistantEffort,
              models: { ...p.models, [p.assistantProvider]: p.assistantModel },
            }),
          }
        if (checkingVoice || jobs.transcribing.size || recorder)
          throw Error('Дождитесь окончания записи или обработки звука.')
        checkingVoice = true
        try {
          const message = await checkVoice(dir, cmd.target, {
            apiKey: p.keys.openai,
            cloudModel: p.cloudModel,
            language: p.language,
          })
          return { ok: true, message }
        } finally {
          checkingVoice = false
        }
      } catch (error) {
        const message = errorText(error)
        return {
          ok: false,
          message: /fetch failed|timed? ?out|aborted|ENOTFOUND/i.test(message)
            ? 'Сервис не ответил. Проверьте соединение и повторите попытку.'
            : message,
        }
      }
    }
    case 'connectSync': {
      if (
        typeof cmd.repo !== 'string' ||
        typeof cmd.token !== 'string' ||
        typeof cmd.passphrase !== 'string' ||
        !cmd.repo.trim() ||
        !cmd.token.trim() ||
        (cmd.encrypted && !cmd.passphrase.trim()) ||
        ![cmd.encrypted, cmd.audio, cmd.autoSync, cmd.existing].every(
          (flag) => typeof flag === 'boolean',
        )
      )
        throw Error('Заполните настройки GitHub')
      return sync(false, cmd)
    }
    case 'uiLanguage': {
      if (cmd.value !== 'ru' && cmd.value !== 'en') throw Error('Unsupported language')
      const { uiLanguage, summaryPrompt } = vault.prefs
      if (cmd.value === uiLanguage) return
      vault.settings({
        ...vault.prefs,
        uiLanguage: cmd.value,
        summaryPrompt: isDefaultSummaryPrompt(summaryPrompt)
          ? summaryPromptFor(cmd.value)
          : summaryPrompt,
      })
      setUiLanguage(cmd.value)
      rememberInstall(cmd.value)
      trayStatus()
      break
    }
    case 'settings': {
      const p: Settings = {
        ...mergeProviderPreferences(vault.prefs, cmd.prefs),
        uiLanguage: vault.prefs.uiLanguage,
        keys: { ...vault.prefs.keys, ...cmd.keys },
      }
      if (
        !['system', 'dark', 'light'].includes(p.theme) ||
        !accents.includes(p.accent) ||
        typeof p.showVocabulary !== 'boolean' ||
        typeof p.glass !== 'boolean' ||
        !validateVocabulary(p.vocabulary) ||
        !validSectionOrder(p.sectionOrder) ||
        typeof p.showObjects !== 'boolean' ||
        typeof p.showTasks !== 'boolean' ||
        typeof p.markdownObjects !== 'boolean' ||
        !validTaskStatuses(p.taskStatuses) ||
        typeof p.showCalendar !== 'boolean' ||
        typeof p.showDictations !== 'boolean' ||
        typeof p.assistantEnabled !== 'boolean' ||
        typeof p.cliEnabled !== 'boolean' ||
        !['review', 'automatic', 'off'].includes(p.objectMode) ||
        !validProviderPreferences(p) ||
        !['day', 'week'].includes(p.calendarView) ||
        !Array.isArray(p.events) ||
        p.events.some((event) => !isCalendarEvent(event)) ||
        new Set(p.events.map((event) => event.id)).size !== p.events.length ||
        ![0, 2, 5, 10, 15].includes(p.quietMinutes) ||
        typeof p.hotkey !== 'string' ||
        normalizeDictationShortcut(p.hotkey) !== p.hotkey ||
        typeof p.handsFreeHotkey !== 'string' ||
        normalizeDictationShortcut(p.handsFreeHotkey) !== p.handsFreeHotkey ||
        !['gigaam', 'gigaam4', 'parakeet'].includes(p.dictation) ||
        typeof p.autoTranscribe !== 'boolean' ||
        !['whisper', 'openai'].includes(p.meeting)
      )
        throw Error('Проверьте выбранные настройки')
      if (p.dictationCleanup && (!p.cleanupModel.trim() || !p.keys[p.cleanupProvider]?.trim()))
        throw Error(
          t(
            'Укажите модель и API-ключ для обработки диктовки.',
            'Enter a model and API key for dictation cleanup.',
          ),
        )
      validateSchedules(p)
      if (!p.summaryPrompt.trim() || p.summaryPrompt.length > 6000)
        throw Error('Заполните промпт выжимки в разделе «ИИ» или верните исходный текст.')
      if (p.language === 'en' && p.dictation === 'gigaam')
        throw Error('Для английского языка выберите Parakeet Ultra')
      if (p.autoSync && (!p.repo || !p.keys.token || (p.encrypted && !p.keys.passphrase)))
        throw Error('Заполните настройки GitHub')
      if (p.autoIndex && !p.keys[p.provider]) throw Error('Для автоанализа нужен ключ провайдера')
      const reconnect = JSON.stringify(connection(p)) !== JSON.stringify(connection(vault.prefs))
      if (syncing && reconnect)
        throw Error('Дождитесь завершения синхронизации, чтобы изменить подключение.')
      if (shortcutsCollide(p.hotkey, p.handsFreeHotkey, p.listen ? Object.values(p.meetingKeys) : []))
        throw Error(
          t('Эта комбинация уже назначена другому действию.', 'This shortcut is already in use.'),
        )
      shortcuts.apply(p)
      if (reconnect) {
        syncFailed = false
        syncText = ''
        lastSync = undefined
      }
      const resetSummaries =
        JSON.stringify(p.schedules) !== JSON.stringify(vault.prefs.schedules) ||
        JSON.stringify(p.effort) !== JSON.stringify(vault.prefs.effort) ||
        Object.keys(cmd.keys ?? {}).length > 0
      const startSync = p.autoSync && (!vault.prefs.autoSync || !setupComplete())
      if (vault.prefs.micId !== p.micId) verified.mic = signal.mic = false
      if (p.glass !== vault.prefs.glass) {
        setMaterial(library, p.glass)
        if (mini && !mini.isDestroyed()) setMaterial(mini, p.glass)
      }
      if (p.pinned !== vault.prefs.pinned) mini?.setAlwaysOnTop(p.pinned)
      try {
        vault.settings(p)
        if (resetSummaries) summaries?.cancel()
        nativeTheme.themeSource = p.theme
      } catch (error) {
        shortcuts.apply(vault.prefs)
        throw error
      }
      configureKeys()
      trayStatus()
      configureCLI()
      if (startSync && setupComplete()) void sync(true)
      update()
      return true
    }
    case 'window': {
      if (cmd.action === 'hide') jobs ? library.hide() : app.exit()
      else if (cmd.action === 'minimize') library.minimize()
      else if (library.isMaximized()) library.unmaximize()
      else library.maximize()
      return
    }
    case 'input':
      if (cmd.micId !== undefined) {
        const saved = await command({ op: 'settings', prefs: { micId: cmd.micId } })
        if (!saved) return false
      }
      input = cmd.input
      update()
      return true
    case 'start': {
      if (cmd.kind === 'meeting' && (cmd.apps?.length || cmd.pid)) {
        const requested = cmd.apps?.length ? cmd.apps : [{ pid: cmd.pid, name: cmd.source }]
        const selected = [...new Map(requested.map((item) => [item.pid, item])).values()]
        const { apps } = await captureQuery('list')
        for (const app of selected) {
          if (
            !app.pid ||
            !apps.some((x: { pid: number; name: string }) => x.pid === app.pid && x.name === app.name)
          )
            throw Error(
              t(
                'Источник недоступен. Выберите приложения заново.',
                'An app is no longer available. Select audio sources again.',
              ),
            )
        }
        begin(
          'meeting',
          selected.length === 1 ? selected[0].pid : selected.map((app) => app.pid),
          cmd.mic,
          selected.map((app) => app.name).join(', '),
        )
      } else begin(cmd.kind, 0, cmd.mic, cmd.source)
      return
    }
    case 'keep':
      if (recorder?.state.quiet) {
        recorder.keep()
        if (reminderWindow) hideMini()
      }
      break
    case 'pause':
      recorder?.pause()
      trayStatus()
      break
    case 'stop':
      recorder?.stop()
      return
    case 'stopImports':
      return imports.stop()
    case 'dismissImports':
      return imports.dismiss()
    case 'transcribeImports':
      return imports.transcribePending()
    case 'dropFiles':
      if (!Array.isArray(cmd.paths) || !['meeting', 'note'].includes(cmd.kind))
        throw Error('Invalid drop')
      return importFile(cmd.kind, cmd.paths)
    case 'import':
      return importFile(cmd.kind === 'note' ? 'note' : 'meeting')
    case 'sync':
      return sync()
    case 'cancelInstall':
      transfers.get(cmd.id)?.controller.abort()
      return
    case 'cleanupModels': {
      if (checkingVoice || jobs.busy || recorder || imports?.busy || transfers.size || syncing)
        throw Error(
          t('Дождитесь окончания записи и обработки.', 'Wait for recording and processing to finish.'),
        )
      const target = modelCleanupTarget(app.getPath('userData'), dir)
      const bundle = cmd.uninstall
        ? applicationCleanupTarget(app.getPath('exe'), app.getPath('userData'), mac && app.isPackaged)
        : undefined
      let removedApplication = false
      cleaningModels = true
      configureKeys()
      shortcuts.capture(true, vault.prefs)
      try {
        // Release memory-mapped models before moving their directory on Windows.
        await releaseModels()
        modelCleanupTarget(app.getPath('userData'), dir)
        if (existsSync(target)) await shell.trashItem(target)
        models = await listModels(dir)
        if (bundle) {
          applicationCleanupTarget(app.getPath('exe'), app.getPath('userData'), mac && app.isPackaged)
          await shell.trashItem(bundle)
          rmSync(join(app.getPath('userData'), 'installation.json'), { force: true })
          removedApplication = true
          app.quit()
        }
        return true
      } finally {
        if (!removedApplication) {
          cleaningModels = false
          configureKeys()
          shortcuts.capture(editingMeetingKey, vault.prefs)
          update()
        }
      }
    }
    case 'removeModel': {
      const { id } = cmd
      if (id === 'openai' || !models.some((m) => m.id === id && m.installed)) return false
      if (checkingVoice || jobs.busy || recorder || imports?.busy || transfers.has(id))
        throw Error(
          t('Дождитесь окончания записи и обработки.', 'Wait for recording and processing to finish.'),
        )
      const path = await resolveModel(dir, id)
      try {
        if (path) await shell.trashItem(path)
      } catch {
        throw Error(
          t('Не удалось переместить модель в корзину.', 'Could not move the model to the trash.'),
        )
      }
      models = await listModels(dir)
      update()
      return !models.some((m) => m.id === id && m.installed)
    }
    case 'install': {
      const { id } = cmd
      if (quitting || !models.some((m) => m.id === id) || transfers.has(id)) return false
      const controller = new AbortController()
      const done = installModel(
        dir,
        id,
        (p, bytesPerSecond = 0) => {
          downloads[id] = p
          downloadSpeeds[id] = bytesPerSecond
          // Model downloads publish at most a few updates per second without cloning the library.
          broadcast('downloads', { downloads, downloadSpeeds })
        },
        controller.signal,
      )
      transfers.set(id, { controller, done })
      try {
        await done
        models = await listModels(dir)
        return true
      } catch (error) {
        if (controller.signal.aborted) return false
        if (/ENOSPC/.test(errorText(error)))
          throw Error(t('Недостаточно места для модели.', 'Not enough space for the model.'))
        throw Error(
          t(
            'Не удалось скачать модель. Проверьте соединение и повторите попытку.',
            'Could not download the model. Check your connection and try again.',
          ),
        )
      } finally {
        transfers.delete(id)
        delete downloads[id]
        delete downloadSpeeds[id]
        update()
      }
    }
    case 'transcribe':
      jobs.enqueue(cmd.id)
      return
    case 'index':
      return jobs.index(cmd.id)
    case 'rewrite':
      return rewrite(vault.prefs, vault.get(cmd.id), cmd.notes, cmd.instruction)
    case 'search':
      return index.search(vault.all(), vault.prefs, cmd.query)
    case 'ask':
      return ask(index, vault.all(), vault.prefs, cmd.question, cmd.history)
    case 'reviewObjects': {
      const current = vault.get(cmd.id)
      if (
        current.updatedAt !== cmd.revision ||
        !current.suggestions ||
        vault.prefs.objectMode === 'off' ||
        jobs.analyzing.has(cmd.id)
      )
        throw Error(
          t(
            'Список изменился. Откройте предложения ещё раз.',
            'Suggestions changed. Please reopen them.',
          ),
        )
      const { objects, suggestions } = reviewObjects(
        current,
        cmd.accepted,
        cmd.rejected,
        vault.all(),
        vault.prefs,
      )
      vault.update(cmd.id, { objects, suggestions })
      update()
      return true
    }
    case 'createObject': {
      if (!topicValid(cmd.object)) throw Error(t('Проверьте поля объекта.', 'Check object fields.'))
      if (cmd.fromAssistant) {
        const p = vault.prefs
        if (
          !p.assistantEnabled ||
          !p.keys[p.assistantProvider]?.trim() ||
          p.objectMode === 'off' ||
          !topicEnabled(p, cmd.object)
        )
          throw Error(t('Создание объектов отключено.', 'Object creation is disabled.'))
        if (vault.all().some((e) => e.objects.some((o) => topicKeys(o).includes(topicKey(cmd.object)))))
          throw Error(
            t('Этот объект уже есть в библиотеке.', 'This item already exists in your library.'),
          )
      }
      const saved = vault.put({
        ...entry('note', cmd.object.title, ''),
        objectRecord: true,
        objects: [cmd.object],
        status: 'ready',
      })
      update()
      return saved
    }
    case 'recordingTitle': {
      const old = vault.get(cmd.id)
      if (
        old.kind !== 'meeting' ||
        old.deleted ||
        (recorder?.state.entryId !== cmd.id && (!old.endedAt || Date.now() - old.endedAt > 60000))
      )
        return false
      const title = cmd.title.trim().replace(/\s+/gu, ' ').slice(0, 240)
      if (title && title === old.title && old.titleSource === 'manual') return true
      vault.update(cmd.id, {
        title: title || t('Встреча', 'Meeting'),
        titleSource: title ? 'manual' : 'default',
      })
      update()
      return true
    }
    case 'save': {
      const old = vault.get(cmd.id)
      if (old.updatedAt !== cmd.revision)
        throw Error('Запись обновилась на другом устройстве. Скопируйте черновик перед закрытием.')
      const { title, notes, segments, objects, createdAt, endedAt } = { ...old, ...cmd.patch }
      const saved = vault.update(cmd.id, {
        title,
        ...(title !== old.title ? { titleSource: 'manual' as const } : {}),
        notes,
        segments,
        objects,
        createdAt,
        endedAt,
      })
      update()
      return saved
    }
    case 'delete': {
      if (cmd.revision !== undefined && vault.get(cmd.id).updatedAt !== cmd.revision)
        throw Error(
          t('Объект изменился. Откройте его ещё раз.', 'The object has changed. Open it again.'),
        )
      if (
        ['recording', 'importing', 'processing'].includes(vault.get(cmd.id).status) ||
        jobs.analyzing.has(cmd.id)
      )
        throw Error('Дождитесь окончания обработки')
      vault.remove(cmd.id)
      break
    }
  }
  update()
}
async function startup() {
  const systemLanguage =
    app.commandLine.getSwitchValue('lang') || app.getPreferredSystemLanguages()[0] || app.getLocale()
  openingLanguage = /^ru(?:[-_]|$)/i.test(systemLanguage) ? 'ru' : 'en'
  setUiLanguage(openingLanguage)
  dir = join(app.getPath('userData'), 'models')
  const root = join(app.getPath('userData'), 'vault')
  openingProtection = Vault.protection(root)
  if (Vault.isNew(root) || process.argv.includes('--onboarding')) bootPhase = 'setup'
  try {
    const marker = JSON.parse(readFileSync(join(app.getPath('userData'), 'installation.json'), 'utf8'))
    if (marker.pendingAccess === true) {
      bootPhase = 'setup'
      setupAccess = true
      setupMicId = typeof marker.micId === 'string' ? marker.micId : undefined
      setupHotkey = initialDictationShortcut(marker.hotkey, process.platform, !!marker.handsFreeHotkey)
      setupHandsFreeHotkey = initialHandsFreeShortcut(marker.handsFreeHotkey, setupHotkey)
    }
    openingLanguage = marker.language === 'ru' ? 'ru' : 'en'
    setUiLanguage(openingLanguage)
  } catch {
    bootPhase = 'setup'
  }

  ipcMain.handle('resona', async (e, cmd: Command) => {
    if (
      ![library.webContents, mini?.webContents].includes(e.sender) ||
      e.senderFrame !== e.sender.mainFrame
    )
      throw Error('Неизвестное окно')
    if (changingProtection && cmd.op !== 'snapshot') throw waitForConversion()
    if (cmd.op === 'revealApp' || cmd.op === 'moveToApplications') {
      if (!mac || !app.isPackaged || e.sender !== library.webContents) return false
      if (cmd.op === 'revealApp') {
        shell.showItemInFolder(join(process.execPath, '../../..'))
        return true
      }
      if (!outsideApplications || recorder || imports?.busy || syncing || jobs?.busy || transfers.size)
        return false
      return app.moveToApplicationsFolder({ conflictHandler: () => false })
    }
    if (cmd.op === 'repairAccess' || (cmd.op === 'restart' && !startupError)) {
      if (!mac || e.sender !== library.webContents || !library.isFocused()) return false
      if (recorder || jobs?.busy || syncing || imports?.busy || checkingVoice || transfers.size)
        throw Error(
          t('Дождитесь окончания записи и обработки.', 'Wait for recording and processing to finish.'),
        )
      if (cmd.op === 'restart') {
        app.relaunch({
          args: [...process.argv.slice(1).filter((arg) => arg !== '--setup-access'), '--setup-access'],
        })
        app.quit()
        return true
      }
      if (!app.isPackaged || outsideApplications)
        throw Error(t('Запустите Resona из «Программ».', 'Open Resona from Applications.'))
      if (cmd.op !== 'repairAccess') return false
      const { what } = cmd
      if (what !== 'mic' && what !== 'keys' && what !== 'system') throw Error('Unknown resource')
      if (what === 'keys' ? await probeKeys() : permissions()[what] === 'granted' || verified[what]) {
        if (jobs) {
          configureKeys()
          update()
        } else await checkSetupKeys()
        return true
      }
      const resource =
        what === 'keys'
          ? permissions().issue === 'input'
            ? 'ListenEvent'
            : 'Accessibility'
          : what === 'system'
            ? 'ScreenCapture'
            : 'Microphone'
      await new Promise<void>((resolve, reject) => {
        execFile(
          '/usr/bin/tccutil',
          ['reset', resource, 'run.devos.resona'],
          { timeout: 8000 },
          (err) => {
            if (err)
              reject(
                Error(
                  t(
                    'Не удалось обновить разрешение. Удалите Resona из списка macOS и добавьте заново.',
                    'Could not reset permission. Remove and re-add Resona in System Settings.',
                  ),
                ),
              )
            else resolve()
          },
        )
      })
      await request(what, true)
      if (jobs) {
        configureKeys()
        update()
      } else await checkSetupKeys()
      return true
    }
    if (!jobs) {
      if (cmd.op === 'quit') app.exit()
      if (cmd.op === 'window') return command(cmd)
      if (cmd.op === 'boot') return bootState()
      if (cmd.op === 'restart' && startupError) {
        app.relaunch()
        app.exit()
      }
      if (cmd.op === 'unlock') {
        // The renderer sends this only after painting the library access explanation.
        const recovering = typeof cmd.password === 'string' && bootPhase === 'locked'
        if (
          (!recovering && (bootPhase !== 'opening' || cmd.password !== undefined)) ||
          unlocking ||
          startupError ||
          e.sender !== library.webContents
        )
          return
        unlocking = true
        try {
          await openLibrary(root, pendingSetup, cmd.password)
          pendingSetup = undefined
          return true
        } catch (error) {
          if (error instanceof PasswordError) return false
          if (error instanceof KeyStoreUnavailable) bootPhase = 'locked'
          else startupError = errorText(error)
          library.webContents.send('boot', bootState())
        } finally {
          unlocking = false
        }
        return
      }
      // Permission checks do not read or write the library.
      if (bootPhase === 'opening' || startupError) return
      if (cmd.op === 'microphones') return (await captureQuery('microphones')).devices
      if (cmd.op === 'keyboardSettings') {
        if (mac)
          await shell.openExternal('x-apple.systempreferences:com.apple.Keyboard-Settings.extension')
        return
      }
      if (cmd.op === 'microphone' && bootPhase === 'setup') {
        setupMicId = cmd.id
        verified.mic = signal.mic = false
        rememberInstall(openingLanguage, true)
      } else if (cmd.op === 'setupAccess' && bootPhase === 'setup') {
        openingLanguage = cmd.language === 'en' ? 'en' : 'ru'
        rememberInstall(openingLanguage, true)
        setupAccess = true
      } else if (cmd.op === 'dictationShortcut' && bootPhase === 'setup') {
        const hotkey = normalizeDictationShortcut(cmd.value)
        if (!hotkey || hotkey !== cmd.value) throw Error('Invalid dictation shortcut')
        const hold = cmd.mode === 'handsFree' ? (setupHotkey ?? initialShortcut) : hotkey
        const handsFree =
          cmd.mode === 'handsFree' ? hotkey : (setupHandsFreeHotkey ?? defaultHandsFreeShortcut())
        if (shortcutsCollide(hold, handsFree))
          throw Error(
            t('Эта комбинация уже назначена другому действию.', 'This shortcut is already in use.'),
          )
        setupHotkey = hold
        setupHandsFreeHotkey = handsFree
        rememberInstall(openingLanguage, true)
      } else if (cmd.op === 'captureDictation' && bootPhase === 'setup') {
        if (!library.isFocused()) return null
        return setupKeys.capture()
      } else if (cmd.op === 'cancelDictationCapture') {
        setupKeys.cancelCapture()
        return
      } else if (cmd.op === 'access') {
        await request(cmd.what)
        if (cmd.what === 'keys') keyProbeReady = await probeKeys(initialShortcut)
      } else if (cmd.op === 'check') {
        await Promise.all([checkAudio(setupMicId ?? ''), checkSetupKeys()])
      } else if (cmd.op === 'initialize') {
        openingLanguage = cmd.language === 'en' ? 'en' : 'ru'
        if (bootPhase === 'setup')
          pendingSetup = {
            language: openingLanguage,
            skip: cmd.skip === true,
            hotkey: setupHotkey,
            handsFreeHotkey: setupHandsFreeHotkey,
            micId: setupMicId,
          }
        else if (pendingSetup) pendingSetup.language = openingLanguage
        bootPhase = 'opening'
        setupKeys.stop()
        setupAccess = false
        library.webContents.send('boot', bootState())
        return
      } else return
      notifyAccess()
      return
    }
    if (cmd.op === 'guide' && e.sender === library.webContents) {
      const file = (cmd.doc === 'INSTALL' ? 'INSTALL' : 'GUIDE') + t('.ru.md', '.md')
      return shell.openExternal('https://github.com/davidyich/resona/blob/main/' + file)
    }
    if (cmd.op === 'updates') {
      if (e.sender !== library.webContents || !setupComplete()) return
      return updateCommand(cmd)
    }
    if (cmd.op === 'snapshot') return snapshot(mini?.webContents === e.sender)
    if (
      (['ask', 'search', 'reviewObjects', 'createObject', 'vocabularySample', 'dropFiles'].includes(
        cmd.op,
      ) ||
        cmd.op === 'libraryEncryption' ||
        cmd.op === 'openObjectsFolder' ||
        cmd.op === 'connectSync' ||
        cmd.op === 'copyPhrase' ||
        cmd.op === 'copyLibraryPassword' ||
        cmd.op === 'probe' ||
        cmd.op === 'removeModel' ||
        cmd.op === 'captureDictation' ||
        cmd.op === 'dictate' ||
        cmd.op === 'keyboardSettings') &&
      e.sender !== library.webContents
    )
      throw Error('Откройте настройки библиотеки')
    return command(cmd)
  })
  // The renderer snapshots its URL loaders on navigation. Register the scheme
  // before loading the library, including the first-run permission screen.
  protocol.handle('resona-audio', (req) =>
    vault ? audioResponse(vault, req) : new Response(null, { status: 503 }),
  )
  library = buildWindow(false)
  library.once('ready-to-show', () => library.show())
  app.on('activate', showLibrary)
}

async function openLibrary(root: string, setup?: SetupChoice, password?: string) {
  const first = Vault.isNew(root)
  vault = await Vault.open(root, safeStorage, password)
  if (setup) {
    const old = vault.prefs
    vault.settings({
      ...old,
      onboarded: true,
      modelsReviewed: setup.skip,
      autoTranscribe: first ? false : old.autoTranscribe,
      uiLanguage: setup.language,
      hotkey: setup.hotkey ?? old.hotkey,
      handsFreeHotkey: setup.handsFreeHotkey ?? old.handsFreeHotkey,
      micId: setup.micId ?? old.micId,
    })
    if (vault.prefs.micId !== (setupMicId ?? '')) verified.mic = signal.mic = false
    rememberInstall(vault.prefs.uiLanguage)
  }
  const prefs = vault.prefs
  const hotkey = initialDictationShortcut(prefs.hotkey, process.platform, !!prefs.handsFreeHotkey)
  const handsFreeHotkey = initialHandsFreeShortcut(
    prefs.handsFreeHotkey,
    hotkey,
    process.platform,
    Object.values(prefs.meetingKeys),
  )
  const summaryPrompt = isDefaultSummaryPrompt(prefs.summaryPrompt)
    ? summaryPromptFor(prefs.uiLanguage)
    : prefs.summaryPrompt
  const accent = normalizeAccent(prefs.accent)
  if (
    hotkey !== prefs.hotkey ||
    handsFreeHotkey !== prefs.handsFreeHotkey ||
    summaryPrompt !== prefs.summaryPrompt ||
    accent !== prefs.accent
  )
    vault.settings({ ...prefs, hotkey, handsFreeHotkey, summaryPrompt, accent })
  setUiLanguage(vault.prefs.uiLanguage)
  nativeTheme.themeSource = vault.prefs.theme
  models = await listModels(dir)
  keys = new Keys(keyEvent)
  jobs = new Jobs(vault, dir, update, alertUser, (data) => {
    broadcast('progress', data)
    overlay.progress(data)
  })
  imports = new ImportQueue(vault, jobs, refreshImport, alertUser)
  setMaterial(library, vault.prefs.glass)
  trayStatus()
  update()
  let draining = false
  app.on('before-quit', (e) => {
    if (quitting) return
    e.preventDefault()
    if (draining) return
    draining = true
    summaries?.cancel()
    stopCLI?.()
    index.clear()
    shortcuts.unregister()
    keys.stop()
    recorder?.stop()
    const pending = Array.from(transfers.values(), ({ controller, done }) => {
      controller.abort()
      return done
    })
    void Promise.allSettled([
      changingProtection,
      imports.stop(),
      recorder?.done,
      closeSpeech(),
      updates.cancel(),
      ...pending,
    ]).then(() => {
      quitting = true
      app.quit()
    })
  })
  configureKeys()
  try {
    shortcuts.apply(vault.prefs)
  } catch (err) {
    alertUser(errorText(err))
  }
  configureCLI()
  const check = () => {
    if (setupComplete() && vault.prefs.autoSync) void sync(true)
  }
  check()
  setInterval(check, 120000).unref()
  summaries = new Summaries(
    vault,
    (busy) => {
      if (summarizing !== busy) {
        summarizing = busy
        update()
      }
    },
    alertUser,
  )
  const checkSummaries = () => {
    if (
      !draining &&
      !changingProtection &&
      setupComplete() &&
      !syncing &&
      !recorder &&
      !jobs.analyzing.size
    )
      void summaries?.tick()
  }
  checkSummaries()
  setInterval(checkSummaries, 60000).unref()
}
