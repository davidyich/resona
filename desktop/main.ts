import { LibraryUpdates } from './library-updates'
import { appId, productName, testBuild } from './build-channel'
import { execFile } from 'node:child_process'
import { writeFile } from 'node:fs/promises'
import { applicationIcon, trayIcon, updateApplicationIcons } from './app-icons'
import { CompactProgress } from './compact-progress'
import { setupCompactMaterial } from './compact-material'
import { RecordingDetails, thumbnailURL } from './recording-details'
import { validWebLink } from './materials'
import { existsSync, mkdirSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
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
import { topicValid, topicEnabled, topicKey, topicKeys, validExcludedAnalysisTypes } from './objects'
import { compareVersions, Updates, releasesUrl } from './updates'
import { safeReleaseLink } from './release-notes'
import { TestUpdateAccess, testRepo } from './test-updates'
import { StartupController, startupSettingsUrl } from './startup'
import {
  eraseLibraryFiles,
  libraryDestination,
  libraryLocation,
  moveLibraryFiles,
  rememberLibrary,
} from './library-location'
import { MacUpdates } from './mac-updates'
import { applicationCleanupTarget, modelCleanupTarget } from './uninstall'
import { shutdown as releaseModels } from '../speech/runtime'
import { LibraryIndex } from './retrieval'
import { ask } from './assistant'
import { createAssistantDocument } from './assistant-document'
import { linkObject, reviewObjects } from './suggestions'
import { serveLibrary } from './agent-server'
import { isCalendarEvent } from './calendar-recurrence'
import { MeetingKeys } from './shortcuts'
import { claimOriginal, waitForOriginal } from './library-ownership'
import { regularInstanceProbe, watchRegularInstance } from './shortcut-priority'
import { mergeProviderPreferences, publicSettings, validProviderPreferences } from './provider-settings'
import {
  eraseConfirmation,
  isDefaultSummaryPrompt,
  locale,
  setUiLanguage,
  summaryPromptFor,
  t,
  translateMessage,
} from './i18n'
import {
  app,
  autoUpdater,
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
import { SyncSchedule } from './sync-schedule'
import {
  captureQuery,
  permissions,
  openAccessSettings,
  request,
  Keys,
  helper,
  mac,
  probeKeys,
  refreshAudioAccess,
} from './system'
import {
  entry,
  maxRecordingPreviewBytes,
  validSectionOrder,
  accents,
  normalizeAccent,
  type BootState,
  onboardingFeatures,
  recordingEnabled,
  type Command,
  type Entry,
  type Kind,
  type Model,
  type Snapshot,
  type SourceApp,
  type AudioInput,
  type WindowState,
  type Settings,
} from './domain'
import { audioResponse, Recorder } from './media'
import { validateVocabulary } from './vocabulary'
import { DictationDraft } from './recognize'
import { Jobs, errorText, noSpeechMessage } from './processing'
import { Summaries, validateSchedules } from './summaries'
import { Recipes, validRecipes } from './recipes'
import { recipeSettingsChanged } from './recipe-config'
import { checkProvider, daySummary } from './analysis'
import { checkCleanup } from './dictation-cleanup'
import { checkVoice } from './voice-check'
import { checkConnection, synchronize } from '../sync'
import { DictationOverlay } from './dictation-overlay'
import { cudaSupported, cudaInstalled, cudaBytes, cudaDir, installCuda } from '../speech/cuda-pack'
import { closeSpeech, installModel, listModels, warmDictation } from '../speech'
import { configureModelFallback, resolveLocalModel } from '../speech/models'
import { setModelDetached } from '../speech/model-storage'
import { previewSelected, selectLibrary, selectedLibrary, type OriginalLibrary } from './test-workspace'
import {
  isMeetingModel,
  recommendedDictation,
  recommendedMeeting,
  speechDefaultsForLanguage,
} from '../speech/types'

app.setName(productName)
if (process.platform === 'win32') app.setAppUserModelId(appId)
const customProfile = app.commandLine.hasSwitch('user-data-dir')
const isolatedProfile = testBuild || customProfile
// Chromium's single-instance lock, browser session, models and vault must all
// use the test directory before any of the app services start up.
if (testBuild && !customProfile) {
  const profile = join(app.getPath('appData'), productName)
  mkdirSync(profile, { recursive: true })
  app.setPath('userData', profile)
  app.setPath('sessionData', profile)
}
const profile = app.getPath('userData')
// Isolated test runners may only open their own adjacent Resona fixture.
const originalProfile = join(customProfile ? dirname(profile) : app.getPath('appData'), 'Resona')
const usingOriginal = __RESONA_TEST_TOOLS__ && testBuild && previewSelected(profile)
let previewLibrary = false
let releaseOriginal: (() => void) | undefined
let yieldingOriginal = false
let original: OriginalLibrary | undefined

const login = new StartupController(app, {
  platform: process.platform,
  execPath: process.execPath,
  isolatedProfile,
})
let loginState: ReturnType<typeof login.read>
let selectedFolder: string | undefined
const applicationDirectory = mac
  ? dirname(dirname(dirname(process.execPath)))
  : dirname(process.execPath)
protocol.registerSchemesAsPrivileged([
  {
    scheme: 'resona-audio',
    privileges: { standard: true, secure: true, stream: true, supportFetchAPI: true },
  },
])
const initialShortcut = defaultDictationShortcut()
if (process.argv.includes('--diagnose-dictation')) {
  void app.whenReady().then(async () => {
    const [hook] = await Promise.all([probeKeys(), refreshAudioAccess()])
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
        dialog.showErrorBox(productName, errorText(err))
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
  goal?: 'combined' | 'dictation'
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
let recipes: Recipes | undefined
let summarizing = false
let setupAccess = process.argv.includes('--setup-access')
let pendingReleaseNotes = false
function rememberInstall(language: Settings['uiLanguage'], pendingAccess = false) {
  if (usingOriginal) return
  // The installation marker is available before the library is opened.
  writeFileSync(
    join(app.getPath('userData'), 'installation.json'),
    JSON.stringify({
      // This marker belongs to the user installation and survives app updates.
      version: 1,
      appVersion: app.getVersion(),
      ...(pendingAccess && setupMicId !== undefined ? { micId: setupMicId } : {}),
      language,
      pendingAccess,
      ...(pendingAccess && setupHotkey ? { hotkey: setupHotkey } : {}),
      ...(pendingAccess && setupHandsFreeHotkey ? { handsFreeHotkey: setupHandsFreeHotkey } : {}),
    }),
    { mode: 0o600 },
  )
}
let shortcutsReserved = false
let keyProbeReady = false
let editingMeetingKey = false
let cleaningModels = false
let selectedMode: 'library' | 'mini' = 'library'
function notifyAccess() {
  if (bootPhase !== 'opening') broadcast('boot', bootState())
}
async function checkSetupKeys(fresh = false) {
  if (shortcutsReserved) return
  keyProbeReady = (await probeKeys(fresh)) && !shortcutsReserved
  notifyAccess()
}
// A change in System Settings may reach the responsible process after the
// window regains focus. A silent probe never records audio or requests access.
async function refreshPermissions(reason: 'focus' | 'panel' | 'repairKeys' = 'panel') {
  const freshAudio = await refreshAudioAccess()
  if (quitting || draining || updateInstalling) return false
  if (freshAudio) {
    const access = permissions()
    for (const id of ['mic', 'system'] as const) {
      if (access[id] !== 'granted') verified[id] = signal[id] = false
    }
  }
  if (!keys) {
    if (bootPhase !== 'opening') await checkSetupKeys(reason === 'repairKeys')
    return freshAudio
  }
  if (
    !shortcutsReserved &&
    !recorder &&
    (reason === 'repairKeys' || (vault.prefs.listen && setupComplete()))
  ) {
    const ready = !mac || (await probeKeys(reason === 'repairKeys'))
    if (quitting || draining || updateInstalling || recorder) return false
    if (ready) configureKeys()
    else if (keys.ready && keys.issue !== 'failed') keys.stop()
  }
  update()
  return freshAudio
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
let cuda: Snapshot['cuda']
function refreshCuda() {
  cuda = cudaSupported()
    ? {
        installed: cudaInstalled(dir),
        bytes: cudaBytes,
        damaged: existsSync(cudaDir(dir)) && !cudaInstalled(dir),
      }
    : undefined
}
const transfers = new Map<Model | 'cuda', { controller: AbortController; done: Promise<boolean> }>()
const outsideApplications = mac && app.isPackaged && !process.execPath.startsWith('/Applications/')
const verified = { mic: false, system: false }
const signal = { mic: false, system: false }
let input: Snapshot['input'] = { pid: 0, name: 'Весь компьютер', mic: true }
let activeInput: Snapshot['activeInput']
let recordMode: Snapshot['recordMode'] = 'meeting'

function bootState(): BootState {
  if (bootPhase === 'opening' || startupError)
    return {
      phase: 'opening',
      testBuild,
      previewLibrary: usingOriginal,
      error: startupError,
      language: openingLanguage,
      mac,
      libraryProtection: openingProtection,
    }
  const access = permissions()
  return {
    phase: bootPhase,
    testBuild,
    previewLibrary: usingOriginal,
    ...(bootPhase === 'locked' && original && !previewLibrary
      ? { legacyPassword: !Vault.hasRecovery(original.root) }
      : {}),
    resumeAccess: setupAccess,
    language: openingLanguage,
    mac,
    outsideApplications,
    permissions: {
      ...access,
      shortcutsReserved,
      hook: !shortcutsReserved && access.keys && keyProbeReady,
    },
    prefs: {
      hotkey: setupHotkey ?? initialShortcut,
      handsFreeHotkey: setupHandsFreeHotkey ?? defaultHandsFreeShortcut(),
      micId: setupMicId ?? '',
    },
    verified,
    signal,
  }
}

async function checkAudio(micId: string, source: 'mic' | 'system' | 'both' = 'both') {
  if (!['mic', 'system', 'both'].includes(source)) throw Error('Invalid audio source')
  if (source !== 'system') verified.mic = signal.mic = false
  if (source !== 'mic') verified.system = signal.system = false
  if (jobs) update()
  else broadcast('boot', bootState())
  const result = await captureQuery('probe', source, micId)
  if (source !== 'system' && micId === (vault?.prefs.micId ?? setupMicId ?? '')) {
    verified.mic = !!result.mic
    signal.mic = verified.mic && !!result.micSignal
  }
  if (source !== 'mic') {
    verified.system = !!result.system
    signal.system = verified.system && !!result.systemSignal
  }
}

let recordingDetails: RecordingDetails | undefined
let finalizingCapture: Promise<void> | undefined
let finalizingDictation: Promise<void> | undefined
let parallelDictation: Recorder | undefined
let shortcutDictation: Recorder | undefined
function currentDictation() {
  return recorder?.state.kind === 'dictation' ? recorder : parallelDictation
}
function snapshot(compact = false): Snapshot {
  const live = recordingDetails
  const entries = compact
    ? live && !live.discarded
      ? [live.view(vault.get(live.id))]
      : []
    : vault.all().map((entry) => (live?.id === entry.id ? live.view(entry) : entry))
  return {
    ...windowState(compact),
    revision: vault.revision,
    entries,
    media: entries.filter((e) => vault.available(e.id)).map((e) => e.id),
  }
}
function windowState(compact = false): WindowState {
  const { prefs, keys: savedKeys } = publicSettings(vault.prefs)
  return {
    recordMode,
    input,
    activeInput,
    testBuild,
    originalLibrary: usingOriginal,
    originalArchive: compact ? undefined : vault.originalArchive,
    previewLibrary,
    appVersion: app.getVersion(),
    prefs: compact
      ? {
          ...prefs,
          events: [],
          vocabulary: [],
          topicStyles: [],
          excludedAnalysisTypes: [],
          summaryPrompt: '',
          analysisPrompt: '',
          cleanupPrompt: '',
        }
      : prefs,
    keys: savedKeys,
    libraryProtection: vault.libraryProtection,
    archivePasswordShared: vault.archivePasswordShared,
    libraryPath: original?.root ?? vault.root,
    startup: loginState,
    markdownError: vault.markdownError,
    transcriptError: vault.transcriptError,
    active: recorder?.state ?? null,
    dictationId: currentDictation()?.state.entryId,
    permissions: {
      ...permissions(),
      shortcutsReserved,
      hook: !shortcutsReserved && keys.ready && vault.prefs.listen,
      issue: keys.issue,
    },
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
    cuda,
    downloads,
    downloadSpeeds,
    syncing,
    syncText,
    setupAccess,
    lastSync,
    syncFailed,
    notice,
    keyNotice: !!notice && notice === keyNotice,
    imports: imports.status,
    queue: [...jobs.transcribing],
    progress: jobs.progress,
    transcriptionDevices: jobs.devices,
    ...(__RESONA_TEST_TOOLS__ &&
      testBuild &&
      !compact && { lastMeetingPerformance: jobs.lastMeetingPerformance }),
    summarizing,
    analyzing: [...jobs.analyzing],
  }
}
function broadcast(channel: string, data: unknown) {
  for (const win of [library, mini])
    if (win && !win.isDestroyed() && win.isVisible()) win.webContents.send(channel, data)
}
const overlay = new DictationOverlay(
  (cmd) => {
    const active = currentDictation()
    if (!active) return
    if (cmd === 'stop') active.stop()
    else {
      active.pause()
      if (active === recorder) trayStatus()
      update()
    }
  },
  () => vault.prefs,
)
let awake: number | undefined
let reminderWindow = false
// Large imports can change stages many times within a frame. Avoid cloning
// the entire library for every intermediate stage of a short file.
let refreshTimer: NodeJS.Timeout | undefined
function refreshImport() {
  if (!imports?.busy || imports.status?.phase === 'stopping') return update()
  refreshTimer ??= setTimeout(update, 100)
}
const libraryUpdates = new LibraryUpdates()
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
    library.webContents.send(
      'state',
      libraryUpdates.revision === vault.revision ? windowState() : libraryUpdates.next(snapshot()),
    )
  }
  fitIdleMini()
  syncCompactProgress()
  if (mini && !mini.isDestroyed() && mini.isVisible()) mini.webContents.send('state', snapshot(true))
}
// Keep the full renderer mounted so a draft, scroll position or selection survives collapse.
const bar = { width: 362, height: 76 }
const meetingBarWidth = 222
const expandedBar = { width: bar.width, height: 322 }
let recordingBounds: Electron.Rectangle | undefined
let miniReady = false
let pendingMini: 'active' | 'inactive' | undefined
let collapsedBounds: Electron.Rectangle | undefined
let sourcePlacement: { bounds: Electron.Rectangle; below: boolean; shift: number } | undefined
function fit(bounds: Electron.Rectangle) {
  const area = screen.getDisplayMatching(bounds).workArea
  const x = Math.max(area.x, Math.min(bounds.x, area.x + area.width - bounds.width))
  const y = Math.max(area.y, Math.min(bounds.y, area.y + area.height - bounds.height))
  return { ...bounds, x, y }
}
function idleMiniWidth() {
  return !(vault.prefs.meetingsEnabled && vault.prefs.voiceNotesEnabled) && !recorder
    ? meetingBarWidth
    : bar.width
}
const compactProgress = new CompactProgress((id, phase) => jobs.cancel(id, phase))
function syncCompactProgress() {
  if (!jobs?.busy || recorder || !mini || mini.isDestroyed() || !mini.isVisible())
    return compactProgress.close()
  // Dictations have their own progress indicator, including outside compact mode.
  const transcription = [...jobs.transcribing].find((key) => key !== overlay.processingId)
  const id = transcription ?? jobs.analyzing.values().next().value
  if (!id) return compactProgress.close()
  try {
    compactProgress.show(mini, id, {
      phase: transcription ? 'transcribing' : 'analyzing',
      percent: jobs.progress[id] ?? 0,
      language: vault.prefs.uiLanguage,
      theme: vault.prefs.theme,
      glass: vault.prefs.glass,
    })
  } catch (error) {
    // A window manager refusing the accessory must never abort transcription.
    compactProgress.close()
    console.warn(errorText(error))
  }
}
function fitIdleMini() {
  if (!mini || mini.isDestroyed() || recordingBounds) return
  const bounds = collapsedBounds ?? mini.getBounds()
  const width = idleMiniWidth()
  if (bounds.width === width) return
  const next = fit({ ...bounds, width, x: bounds.x + Math.round((bounds.width - width) / 2) })
  if (collapsedBounds) collapsedBounds = next
  else mini.setBounds(next)
}
function planSourceMenu() {
  if (!mini || mini.isDestroyed() || !mini.isVisible() || recordingBounds) return
  if (sourcePlacement) return sourcePlacement
  const dock = mini.getBounds()
  const area = screen.getDisplayMatching(dock).workArea
  const height = 368
  const spaceAbove = dock.y - area.y
  const spaceBelow = area.height - spaceAbove - bar.height
  const below = spaceAbove < height - bar.height && spaceBelow > spaceAbove
  const y = dock.y + (below ? 0 : bar.height - height)
  const x = dock.x + Math.round((dock.width - bar.width) / 2)
  const bounds = fit({ x, y, width: bar.width, height })
  return { bounds, below, shift: x - bounds.x }
}
function resizeMini(expanded: boolean) {
  if (!mini || mini.isDestroyed() || recordingBounds) return
  if (expanded) {
    if (collapsedBounds) return true
    sourcePlacement = planSourceMenu()
    if (!sourcePlacement) return
    collapsedBounds = mini.getBounds()
    mini.setBounds(sourcePlacement.bounds)
    return true
  } else if (collapsedBounds) {
    const current = mini.getBounds()
    const dx = sourcePlacement ? current.x - sourcePlacement.bounds.x : 0
    const dy = sourcePlacement ? current.y - sourcePlacement.bounds.y : 0
    mini.setBounds(fit({ ...collapsedBounds, x: collapsedBounds.x + dx, y: collapsedBounds.y + dy }))
    collapsedBounds = undefined
    sourcePlacement = undefined
    fitIdleMini()
  }
}
function fitRecordingWidget() {
  if (!mini || mini.isDestroyed()) return
  if (recordingDetails && !recordingBounds) {
    resizeMini(false)
    const previous = mini.getBounds()
    const area = screen.getDisplayMatching(previous).workArea
    const width = Math.min(area.width, expandedBar.width)
    const height = Math.min(area.height, expandedBar.height)
    const x = previous.x + Math.round((previous.width - width) / 2)
    const y = previous.y + previous.height - height
    const next = fit({ x, y, width, height })
    recordingBounds = { ...previous, x: previous.x - next.x, y: previous.y - next.y }
    mini.setBounds(next)
  } else if (!recordingDetails && recordingBounds) {
    const { x, y } = mini.getBounds()
    mini.setBounds(fit({ ...recordingBounds, x: x + recordingBounds.x, y: y + recordingBounds.y }))
    recordingBounds = undefined
  }
}
function hideMini() {
  pendingMini = undefined
  reminderWindow = false
  if (!mini || mini.isDestroyed()) return
  compactProgress.close()
  mini.hide()
  resizeMini(false)
}
function showLibrary() {
  if (!library || library.isDestroyed()) return
  restoreDock()
  selectedMode = 'library'
  hideMini()
  // Hidden renderers miss updates. A quick switch can skip both Electron's
  // show event and the document's visibilitychange, so sync before revealing.
  if (jobs && !library.isVisible())
    library.webContents.send('state', libraryUpdates.next(snapshot(), true))
  if (library.isMinimized()) library.restore()
  library.show()
  library.focus()
}
function revealMini() {
  if (!pendingMini || !miniReady || !mini || mini.isDestroyed()) return
  const inactive = pendingMini === 'inactive'
  pendingMini = undefined
  if (inactive && library.isVisible() && !library.isMinimized()) return
  fitRecordingWidget()
  fitIdleMini()
  library.hide()
  mini.webContents.send('state', snapshot(true))
  if (inactive) mini.showInactive()
  else mini.show()
  syncCompactProgress()
}
function showMini(inactive = false, anchor?: { x: number; y: number; width: number; height: number }) {
  if (
    !jobs ||
    !setupComplete() ||
    (!recorder && !vault.prefs.meetingsEnabled && !vault.prefs.voiceNotesEnabled)
  ) {
    if (!inactive) showLibrary()
    return
  }
  if (!inactive) {
    restoreDock()
    selectedMode = 'mini'
    reminderWindow = false
  }
  pendingMini = inactive ? 'inactive' : 'active'
  if (!mini || mini.isDestroyed()) {
    miniReady = false
    collapsedBounds = undefined
    sourcePlacement = undefined
    recordingBounds = undefined
    mini = buildWindow(true)
    const { x, y, width, height } = screen.getDisplayMatching(library.getBounds()).workArea
    mini.setBounds(
      fit({ ...bar, x: x + Math.round((width - bar.width) / 2), y: y + height - bar.height - 18 }),
    )
    mini.once('ready-to-show', () => {
      miniReady = true
      revealMini()
    })
  }
  if (
    anchor &&
    [anchor.x, anchor.y, anchor.width, anchor.height].every(Number.isFinite) &&
    anchor.width > 0 &&
    anchor.height > 0
  ) {
    const zoom = library.webContents.getZoomFactor()
    const content = library.getContentBounds()
    const left = content.x + anchor.x * zoom
    const top = content.y + anchor.y * zoom
    const center = {
      x: Math.round(left + (anchor.width * zoom) / 2),
      y: Math.round(top + (anchor.height * zoom) / 2),
    }
    const area = screen.getDisplayNearestPoint(center).workArea
    const bounds = mini.getBounds()
    const below = Math.round(top + anchor.height * zoom + 8)
    const above = Math.round(top - bounds.height - 8)
    const y = below + bounds.height <= area.y + area.height ? below : above
    mini.setBounds({
      ...bounds,
      x: Math.max(
        area.x,
        Math.min(Math.round(center.x - bounds.width / 2), area.x + area.width - bounds.width),
      ),
      y: Math.max(area.y, Math.min(y, area.y + area.height - bounds.height)),
    })
  } else if (!mini.isVisible()) mini.setBounds(fit(mini.getBounds()))
  revealMini()
}
let keyNotice = ''
function alertUser(message: string) {
  notice = message
  update()
  if (!library?.isFocused() && Notification.isSupported())
    new Notification({ title: productName, body: translateMessage(message) }).show()
}
const shortcuts = new MeetingKeys((action) => {
  if (shortcutsReserved) return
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
  if (yieldingOriginal || previewLibrary || !vault.prefs.cliEnabled || !setupComplete()) {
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

function yieldOriginal() {
  if (yieldingOriginal || !releaseOriginal || quitting || draining) return
  yieldingOriginal = true
  summaries?.cancel()
  recipes?.cancel()
  stopCLI?.()
  const finish = () => {
    if (draining || quitting) return
    if (
      unlocking ||
      changingProtection ||
      recorder ||
      finalizingCapture ||
      syncing ||
      jobs?.busy ||
      imports?.busy ||
      summarizing ||
      recipes?.busy ||
      transfers.size
    ) {
      setTimeout(finish, 200).unref()
      return
    }
    app.relaunch()
    app.quit()
  }
  finish()
}

function setShortcutPriority(running: boolean) {
  shortcutsReserved = running
  shortcuts.reserve(running)
  if (running) {
    keyProbeReady = false
    editingMeetingKey = false
    setupKeys.stop()
    keys?.stop()
    shortcutDictation?.stop()
    if (notice === keyNotice) notice = ''
    yieldOriginal()
  }
  if (quitting || draining || !library) return
  if (!keys) {
    notifyAccess()
    if (!running && setupAccess) void checkSetupKeys()
    return
  }
  if (!running) {
    configureKeys()
    try {
      shortcuts.apply(vault.prefs)
    } catch (error) {
      alertUser(errorText(error))
    }
  }
  update()
}
function configureKeys() {
  if (shortcutsReserved) return
  if (!vault.prefs.listen && notice === keyNotice) notice = ''
  keys.configure(
    !cleaningModels && !editingMeetingKey && vault.prefs.listen && setupComplete(),
    vault.prefs.hotkey,
    vault.prefs.handsFreeHotkey,
  )
}
// Compact windows use separately clipped materials in setupCompactMaterial.
function setLibraryMaterial(glass: boolean) {
  if (mac) {
    library.setVibrancy(glass ? 'under-window' : null)
    library.setBackgroundColor('#00000000')
  } else {
    const acrylic = Number(release().split('.')[2]) >= 22621
    if (acrylic) library.setBackgroundMaterial(glass ? 'acrylic' : 'none')
    library.setBackgroundColor(
      glass && acrylic ? '#00000000' : nativeTheme.shouldUseDarkColors ? '#101010' : '#ffffff',
    )
  }
}
function buildWindow(compact: boolean) {
  const win = new BrowserWindow({
    icon: applicationIcon({ dark: nativeTheme.shouldUseDarkColors, recording: !!recorder }),
    width: compact ? bar.width : 1030,
    height: compact ? bar.height : 748,
    minWidth: compact ? meetingBarWidth : 560,
    minHeight: compact ? bar.height : 410,
    frame: false,
    show: false,
    title: productName,
    backgroundColor:
      compact || mac ? '#00000000' : nativeTheme.shouldUseDarkColors ? '#101010' : '#ffffff',
    ...(compact
      ? {
          resizable: false,
          transparent: true,
          alwaysOnTop: vault.prefs.pinned,
          skipTaskbar: process.platform !== 'win32' || !recorder,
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
  if (process.platform === 'win32')
    updateApplicationIcons({
      dark: nativeTheme.shouldUseDarkColors,
      recording: !!recorder,
      windows: [win],
    })
  if (compact) {
    setupCompactMaterial(win)
    // macOS moves attached windows after the parent move notification.
    const alignProgress = () => setImmediate(() => compactProgress.position())
    win.on('move', alignProgress)
    win.on('resize', alignProgress)
    win.on('show', () => setImmediate(syncCompactProgress))
    win.on('closed', () => compactProgress.close())
  }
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
    win.on('restore', () => {
      if (jobs) win.webContents.send('state', libraryUpdates.next(snapshot(), true))
    })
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
  win.on('close', (e) => {
    if (!jobs) {
      app.exit()
      return
    }
    if (!quitting) {
      e.preventDefault()
      if (compact) hideMini()
      else closeLibrary()
    }
  })
  if (compact)
    win.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true, skipTransformProcessType: true })
  else
    win.on('focus', () => {
      loginState = login.read()
      if (mac) void refreshPermissions('focus')
      else if (keys) {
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
function closeLibrary() {
  if (!jobs) return app.exit()
  if (!vault.prefs.quitToTray) return app.quit()
  const notify = process.platform === 'win32' && library.isVisible() && Notification.isSupported()
  hideWindows()
  if (mac) app.dock?.hide()
  if (notify) {
    const notification = new Notification({
      title: productName,
      body: t(
        'Приложение скрыто в трее. Нажмите, чтобы открыть.',
        'Hidden in the system tray. Click to reopen.',
      ),
    })
    notification.once('click', showLibrary)
    notification.show()
  }
}
function restoreDock() {
  if (mac && app.dock && !app.dock.isVisible()) void app.dock.show()
}

// Give the accelerator its own menu item. System termination, updates and the
// explicit Quit actions must still go through the normal before-quit handler.
let menuKey = ''
function configureMacMenu() {
  const { quitToTray, uiLanguage } = vault.prefs
  const key = uiLanguage + quitToTray
  if (key === menuKey) return
  menuKey = key
  const actions: Electron.MenuItemConstructorOptions[] = [
    { role: 'about' },
    { type: 'separator' },
    { role: 'services' },
    { type: 'separator' },
    { role: 'hide' },
    { role: 'hideOthers' },
    { role: 'unhide' },
    { type: 'separator' },
  ]
  if (quitToTray)
    actions.push({
      id: 'hide-in-menu-bar',
      label: t('Свернуть в строку меню', 'Hide in Menu Bar'),
      accelerator: 'Command+Q',
      click: closeLibrary,
    })
  actions.push({
    id: 'quit-resona',
    label: t('Выйти из Resona', 'Quit Resona'),
    accelerator: quitToTray ? undefined : 'Command+Q',
    click: () => app.quit(),
  })
  Menu.setApplicationMenu(
    Menu.buildFromTemplate([
      { label: productName, submenu: actions },
      { role: 'fileMenu' },
      { role: 'editMenu' },
      { role: 'viewMenu' },
      { role: 'windowMenu' },
      {
        role: 'help',
        submenu: [{ label: t('Помощь по Resona', 'Resona Help'), click: () => showSupport('help') }],
      },
    ]),
  )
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
let updateInstalling = false
const macUpdates =
  mac && app.isPackaged && !testBuild
    ? new MacUpdates(
        join(process.execPath, '../../..'),
        app.getVersion(),
        app.getPath('temp'),
        autoUpdater,
      )
    : undefined
const testUpdateAccess =
  __RESONA_TEST_TOOLS__ && testBuild
    ? new TestUpdateAccess(
        profile,
        safeStorage,
        !customProfile && process.platform === 'win32' && process.env.LOCALAPPDATA
          ? join(process.env.LOCALAPPDATA, 'Resona Test Access')
          : profile,
      )
    : undefined
const updates = new Updates(
  app.getVersion(),
  mac
    ? 'dmg'
    : existsSync(join(process.execPath, '..', 'Uninstall ' + productName + '.exe'))
      ? 'exe'
      : 'zip',
  (state) => {
    if (library && !library.isDestroyed()) library.webContents.send('updates', state)
  },
  macUpdates && (() => macUpdates.eligible()),
  {
    root: join(profile, testBuild ? 'test-updates' : 'updates'),
    protection: process.platform === 'win32' ? safeStorage : undefined,
  },
  testUpdateAccess,
)
const waitForUpdate = () =>
  Error(
    t(
      'Готовим обновление. Дождитесь перезапуска.',
      'Preparing the update. Wait for Resona to restart.',
    ),
  )
async function updateCommand(cmd: Extract<Command, { op: 'updates' }>) {
  switch (cmd.action) {
    case 'whatsNew': {
      if (!pendingReleaseNotes) return
      const notes = readFileSync(join(__dirname, 'release-notes.md'), 'utf8')
      rememberInstall(vault.prefs.uiLanguage)
      pendingReleaseNotes = false
      return notes
    }
    case 'status':
      return updates.state
    case 'forget':
      return updates.forget()
    case 'check':
      return updates.check()
    case 'cancel':
      return updates.cancel()
    case 'download':
      return updates.download()
    case 'installedRelease':
      return shell.openExternal(releasesUrl(testBuild) + '/tag/v' + app.getVersion())
    case 'releases':
      return shell.openExternal(
        releasesUrl(testBuild) + (updates.state.latest ? '/tag/v' + updates.state.latest : ''),
      )
    case 'open':
      return updates.open(async (file) => {
        const busy = () =>
          recorder ||
          jobs.busy ||
          jobs.analyzing.size ||
          summarizing ||
          recipes?.busy ||
          syncing ||
          changingProtection ||
          imports?.busy ||
          checkingVoice ||
          cleaningModels ||
          transfers.size
        if (busy())
          throw Error(
            t(
              'Дождитесь окончания записи и обработки.',
              'Wait for recording and processing to finish.',
            ),
          )
        if (!library.isFocused()) throw Error(t('Вернитесь в Resona.', 'Return to Resona.'))
        if (macUpdates && updates.state.installation === 'restart' && updates.state.latest) {
          updateInstalling = true
          updates.installing()
          try {
            await macUpdates.install(
              file,
              updates.state.latest,
              () => {
                if (busy() || draining) throw Error('Application became busy')
              },
              prepareQuit,
            )
          } catch {
            updateInstalling = false
            // A native handoff can fail after shortcuts and recordings are stopped.
            // Reopen the unchanged app instead of leaving a half-closed session.
            if (quitting) {
              app.relaunch()
              app.quit()
            } else updates.manual()
          }
          return
        }
        updateInstalling = true
        try {
          const error = await shell.openPath(file)
          if (error)
            throw Error(
              t(
                'Не удалось открыть пакет обновления. Повторите попытку.',
                'Could not open the update package. Try again.',
              ),
            )
          if (!busy()) {
            await prepareQuit()
            app.quit()
          }
        } finally {
          updateInstalling = false
        }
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
  const iconState = { dark: nativeTheme.shouldUseDarkColors, recording: !!active }
  const icon = trayIcon(iconState)
  // Only one of these windows is visible. In compact mode the library is
  // hidden, so the recorder needs its own taskbar button during capture.
  const windows = [library]
  if (process.platform === 'win32' && mini && !mini.isDestroyed()) {
    mini.setSkipTaskbar(!active)
    windows.push(mini)
  }
  updateApplicationIcons({ ...iconState, windows })
  if (!tray) {
    tray = new Tray(icon)
    tray.on('click', toggleWindows)
  } else tray.setImage(icon)
  tray.setToolTip(
    productName +
      (!active ? '' : active.paused ? t(' · Пауза', ' · Paused') : t(' · Идёт запись', ' · Recording')),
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
          visible: vault.prefs.meetingsEnabled,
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
      ]
  if (!active && vault.prefs.voiceNotesEnabled)
    actions.push({
      label: t('Голосовая заметка', 'Record voice note'),
      enabled: setupComplete(),
      click: () => trayCommand({ op: 'start', kind: 'note', mic: true, pid: 0, source: 'Микрофон' }),
    })
  const menu = Menu.buildFromTemplate([
    ...actions,
    {
      label: t('Импорт аудио…', 'Import audio…'),
      visible: vault.prefs.meetingsEnabled || vault.prefs.voiceNotesEnabled,
      enabled: setupComplete(),
      click: () => {
        showLibrary()
        trayCommand({ op: 'import', kind: vault.prefs.meetingsEnabled ? 'meeting' : 'note' })
      },
    },
    { type: 'separator' },
    { label: t('Открыть библиотеку', 'Open library'), click: showLibrary },
    {
      label: t('Компактная панель', 'Compact bar'),
      visible: !!active || vault.prefs.meetingsEnabled || vault.prefs.voiceNotesEnabled,
      enabled: setupComplete(),
      click: () => showMini(),
    },
    {
      label: t('Открыть папку записей', 'Open recordings folder'),
      click: () =>
        void shell.openPath(original?.root ?? vault.root).then((err) => {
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
    configureMacMenu()
    tray.removeAllListeners('right-click')
    tray.on('right-click', () => tray.popUpContextMenu(menu))
  } else tray.setContextMenu(menu)
}
function previewImage(data: Buffer) {
  try {
    const image = nativeImage.createFromBuffer(data)
    if (image.isEmpty()) return
    const { width, height } = image.getSize()
    const small =
      Math.max(width, height) <= 160
        ? image
        : image.resize(width > height ? { width: 160 } : { height: 160 })
    // JPEG turns transparent pixels (including rounded screenshot corners) black.
    const pixels = small.toBitmap()
    for (let i = 3; i < pixels.length; i += 4) {
      if (pixels[i] === 255) continue
      const png = small.toPNG()
      if (png.length <= maxRecordingPreviewBytes) return png
      // Even an uncompressible 112 × 112 RGBA image fits in the thumbnail budget.
      return small.resize(width > height ? { width: 112 } : { height: 112 }).toPNG()
    }
    return small.toJPEG(82)
  } catch {
    return undefined
  }
}
function detailsFor(id: string) {
  if (!recordingDetails || recordingDetails.id !== id || recordingDetails.discarded)
    throw Error(t('Запись завершена.', 'The recording has ended.'))
  return recordingDetails
}
async function checkedApps(selection: AudioInput) {
  const requested = selection.apps?.length
    ? selection.apps
    : selection.pid
      ? [{ pid: selection.pid, name: selection.name }]
      : []
  const selected = [...new Map(requested.map((item) => [item.pid, item])).values()]
  if (selected.length) {
    const { apps } = await captureQuery('list')
    for (const app of selected) {
      if (
        !Number.isInteger(app.pid) ||
        app.pid <= 0 ||
        app.pid > 0x7fffffff ||
        !apps.some((x: SourceApp) => x.pid === app.pid && x.name === app.name)
      )
        throw Error(
          t(
            'Источник недоступен. Выберите приложения заново.',
            'An app is no longer available. Select audio sources again.',
          ),
        )
    }
  }
  return selected
}

function processIds(apps: SourceApp[]) {
  return apps.length > 1 ? apps.map((app) => app.pid) : (apps[0]?.pid ?? 0)
}
function requireRecordingEnabled(kind: Kind) {
  if (!recordingEnabled(vault.prefs, kind))
    throw Error(
      t(
        'Этот режим записи выключен в настройках функций.',
        'This recording mode is disabled in Features settings.',
      ),
    )
}
function begin(kind: Kind, apps: SourceApp[] = [], mic = true, source = '', target?: number) {
  const pid = processIds(apps)
  if (updateInstalling) throw waitForUpdate()
  requireRecordingEnabled(kind)
  if (changingProtection) throw waitForConversion()
  if (yieldingOriginal) throw waitForUpdate()
  if (cleaningModels) throw Error(t('Дождитесь удаления моделей.', 'Wait for model cleanup to finish.'))
  const parent = kind === 'dictation' ? recorder : undefined
  if (parallelDictation || (recorder && !parent) || parent?.state.kind === 'dictation')
    throw Error('Сначала завершите текущую запись')
  if (parent && !parent.canDictate) {
    if (!parent.state.hasMic)
      throw Error(
        t('Встреча записывается без микрофона.', 'The meeting is recording without a microphone.'),
      )
    throw Error(
      t(
        'Диктовка доступна, когда идёт запись с микрофона.',
        'Dictation is available while the microphone is recording.',
      ),
    )
  }
  if (checkingVoice)
    throw Error(t('Дождитесь окончания проверки звука.', 'Wait for the sound check to finish.'))
  if (!parent && mac && (mic || kind !== 'meeting') && permissions().mic !== 'granted' && !verified.mic)
    throw Error('Разрешите микрофон в разделе «Настройки → Система»')
  if (kind === 'meeting' && mac && permissions().system !== 'granted' && !verified.system)
    throw Error('Разрешите системный звук в разделе «Настройки → Система»')
  if (kind === 'dictation' && !models.some((m) => m.id === vault.prefs.dictation && m.installed))
    throw Error('Скачайте модель диктовки в настройках голоса')
  const title = {
    meeting: t('Встреча', 'Meeting'),
    note: t('Голосовая заметка', 'Voice note'),
    dictation: t('Диктовка', 'Dictation'),
  }[kind]
  const item = vault.put({ ...entry(kind, title, source), titleSource: 'default' })
  const insert = target ? keys.target(target, vault.prefs.dictationInsertion) : undefined
  const draft = kind === 'dictation' ? new DictationDraft(vault, vault.prefs, dir) : undefined
  const current = new Recorder(
    parent ?? helper('capture'),
    vault,
    item,
    pid,
    mic,
    (state) => {
      if (!parent) broadcast('level', state)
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
  )
  if (target) shortcutDictation = current
  if (parent) parallelDictation = current
  else recorder = current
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
  const details =
    kind === 'dictation'
      ? undefined
      : new RecordingDetails(
          vault,
          item.id,
          update,
          (error) => alertUser(errorText(error)),
          previewImage,
        )
  if (!parent) {
    activeInput = details
      ? {
          input: { apps, pid: apps[0]?.pid ?? 0, name: source, mic: !!current.state.hasMic },
          micId: vault.prefs.micId,
        }
      : undefined
    recordingDetails = details
    fitRecordingWidget()
    trayStatus()
  }
  update()
  const pending = current.done
    .finally(async () => {
      if (!parent) await finalizingDictation
      await details?.finish()
    })
    .then(() => {
      if (details?.discarded) return
      if (kind === 'dictation') overlay.processing(item.id)
      jobs.afterCapture(item.id, insert, draft)
    })
    .catch((error) => {
      draft?.cancel()
      const message = errorText(error)
      overlay.finish(item.id, false)
      if (details?.discarded) return alertUser(message)
      const saved = vault.get(item.id)
      if (
        saved.tracks.length ||
        saved.objects.length ||
        saved.recordingNotes?.trim() ||
        saved.titleSource === 'manual'
      )
        vault.update(item.id, { message, status: 'failed' })
      else vault.remove(item.id)
      alertUser(message)
    })
    .finally(() => {
      if (shortcutDictation === current) shortcutDictation = undefined
      if (parent) {
        parallelDictation = undefined
        finalizingDictation = undefined
        update()
        return
      }
      recorder = undefined
      activeInput = undefined
      recordingDetails = undefined
      libraryUpdates.revision = undefined
      finalizingCapture = undefined
      fitRecordingWidget()
      if (reminderWindow) hideMini()
      trayStatus()
      update()
    })
  if (parent) finalizingDictation = pending
  else finalizingCapture = pending
  return current
}
function keyEvent(event: string, id?: number) {
  try {
    const dictation = currentDictation()
    if (event === 'ready' && notice === keyNotice) notice = ''
    if (event === 'miss')
      alertUser('Фокус изменился или вставка недоступна. Текст сохранён в диктовках.')
    else if (event === 'denied' && vault.prefs.listen && setupComplete()) {
      keyNotice =
        keys.issue === 'input'
          ? t(
              'Разрешите мониторинг ввода в разделе «Настройки → Система».',
              'Allow Input Monitoring in Settings → System.',
            )
          : keys.issue === 'failed'
            ? t(
                'Клавиши не запустились. Повторите проверку в разделе «Настройки → Система».',
                'Shortcut unavailable. Retry the check in Settings → System.',
              )
            : t(
                'Настройте доступ для диктовки в разделе «Настройки → Система».',
                'Set up dictation in Settings → System to dictate in other apps.',
              )
      alertUser(keyNotice)
    } else if (event === 'down' || event === 'toggle') {
      if (shortcutsReserved) return
      if (dictation) {
        if (dictation.state.handsFree) dictation.stop()
        else if (event === 'toggle') dictation.state.handsFree = true
      } else {
        const started = begin('dictation', [], true, 'Микрофон', id)
        if (event === 'toggle') started.state.handsFree = true
      }
    } else if (
      dictation &&
      (event === 'cancel' || event === 'closed' || (event === 'up' && !dictation.state.handsFree))
    ) {
      dictation.stop()
    }
    update()
  } catch (err) {
    alertUser(errorText(err))
  }
}
async function importFile(kind: 'meeting' | 'note' = 'meeting', dropped?: string[]) {
  requireRecordingEnabled(kind)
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
  if (updateInstalling) throw waitForUpdate()
  if (changingProtection || draining) throw waitForConversion()
  return imports.add(paths, kind)
}
const connection = (p: Settings) => ({
  syncProvider: p.syncProvider,
  syncEndpoint: p.syncEndpoint,
  repo: p.repo,
  audio: p.audio,
  encrypted: p.encrypted,
  passphrase: p.keys.passphrase,
  token: p.keys.token,
})
const syncSchedule = new SyncSchedule()
async function sync(auto = false, setup?: Extract<Command, { op: 'connectSync' }>) {
  if (previewLibrary || yieldingOriginal) return false
  if (updateInstalling) {
    if (auto) return false
    throw waitForUpdate()
  }
  if (syncing || changingProtection || draining || cleaningModels) return false
  if (setup && !setupComplete()) return false
  if (jobs.busy || recorder || imports?.busy) {
    if (auto) return
    throw Error('Дождитесь окончания записи и обработки')
  }
  syncing = true
  syncSchedule.started(Date.now())
  syncFailed = false
  syncText =
    (setup?.syncProvider ?? vault.prefs.syncProvider) === 'cloudflare'
      ? 'Подключаемся к Cloudflare Worker'
      : 'Подключаемся к GitHub'
  update()
  const options = setup
    ? {
        syncProvider: setup.syncProvider ?? 'github',
        syncEndpoint: setup.syncEndpoint ?? '',
        repo: setup.repo.trim(),
        token: setup.token.trim(),
        encrypted: setup.encrypted,
        audio: setup.audio,
        passphrase: setup.encrypted ? setup.passphrase : '',
      }
    : connection(vault.prefs)
  try {
    const store = vault.store()
    const before = vault.prefs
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
    if (options.encrypted) await vault.useArchivePassword(options.passphrase)
    if (setup) {
      // Only commit credentials after the transport and its archive have been verified.
      vault.settings({
        ...vault.prefs,
        repo: options.repo,
        syncProvider: options.syncProvider,
        syncEndpoint: options.syncEndpoint,
        encrypted: options.encrypted,
        audio: options.audio,
        autoSync: setup.autoSync,
        syncMinutes: setup.syncMinutes ?? 2,
        keys: { ...vault.prefs.keys, token: options.token, passphrase: options.passphrase },
      })
      configureKeys()
      configureCLI()
    }
    if (vault.prefs !== before) {
      const current = vault.prefs
      if (current.uiLanguage !== before.uiLanguage) {
        setUiLanguage(current.uiLanguage)
        rememberInstall(current.uiLanguage)
      }
      if (current.glass !== before.glass) setLibraryMaterial(current.glass)
      if (current.pinned !== before.pinned) mini?.setAlwaysOnTop(current.pinned)
      if (!recordingEnabled(current, recordMode))
        recordMode = current.meetingsEnabled ? 'meeting' : 'note'
      if (current.theme !== before.theme) nativeTheme.themeSource = current.theme
      if (JSON.stringify(current.schedules) !== JSON.stringify(before.schedules)) summaries?.cancel()
      if (recipeSettingsChanged(before, current)) recipes?.cancel()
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
async function changeLibrary(cmd: Extract<Command, { op: 'moveLibrary' | 'eraseData' }>) {
  const profile = app.getPath('userData')
  if (!library.isFocused() || !setupComplete() || quitting || draining) return false
  if (cmd.op === 'eraseData' && cmd.confirmation !== eraseConfirmation()) return false
  if (cmd.op === 'moveLibrary' && (!selectedFolder || selectedFolder !== cmd.destination)) return false
  if (
    recorder ||
    finalizingCapture ||
    jobs.busy ||
    jobs.analyzing.size ||
    syncing ||
    imports.busy ||
    summarizing ||
    recipes?.busy ||
    checkingVoice ||
    transfers.size ||
    cleaningModels ||
    changingProtection ||
    ['verifying', 'installing'].includes(updates.state.phase)
  )
    throw Error(
      t(
        'Дождитесь завершения записи, обработки и синхронизации.',
        'Wait for recording, processing and sync to finish.',
      ),
    )

  const root = vault.root
  let cleaned = true
  if (cmd.op === 'moveLibrary') {
    changingProtection = vault.relocate(async (files) => {
      cleaned = await moveLibraryFiles(profile, root, cmd.destination, applicationDirectory, files)
      selectedFolder = undefined
      return cmd.destination
    })
  } else {
    changingProtection = vault.erase(async (files) => {
      modelCleanupTarget(profile, dir)
      if (!(await updates.clearCache())) throw waitForUpdate()
      await testUpdateAccess?.clear()
      if (login.read().registered) login.reset()
      await releaseModels()
      await library.webContents.session.clearStorageData()
      await library.webContents.session.clearCache()
      rmSync(modelCleanupTarget(profile, dir), { recursive: true, force: true })
      eraseLibraryFiles(profile, root, files)
      rmSync(join(profile, 'installation.json'), { force: true })
    })
  }
  try {
    await changingProtection
    if (cmd.op === 'eraseData') {
      stopCLI?.()
      app.relaunch()
      app.quit()
    }
    return { cleaned }
  } finally {
    changingProtection = undefined
    if (!draining) {
      loginState = login.read()
      update()
    }
  }
}
function meetingChoice(model = vault.prefs.meeting) {
  if (!isMeetingModel(model) || (model === 'openai' && vault.prefs.meeting !== 'openai'))
    throw Error(t('Выберите модель в настройках голоса.', 'Choose a model in Voice settings.'))
  if (model === 'gigaam' && vault.prefs.language === 'en')
    throw Error(t('GigaAM v3 поддерживает только русский язык.', 'GigaAM v3 only supports Russian.'))
  return model
}
async function installSpeechModel(id: Model | 'cuda', controller: AbortController) {
  try {
    const publish = (p: number, bytesPerSecond = 0) => {
      downloads[id] = p
      downloadSpeeds[id] = bytesPerSecond
      broadcast('downloads', { downloads, downloadSpeeds })
    }
    if (id === 'cuda') {
      publish(0)
      await installCuda(dir, publish, controller.signal)
      refreshCuda()
      return !controller.signal.aborted && !!cuda?.installed
    }
    if (
      __RESONA_TEST_TOOLS__ &&
      testBuild &&
      usingOriginal &&
      id !== 'openai' &&
      models.some((item) => item.id === id && item.detached)
    ) {
      await setModelDetached(dir, id, false)
    } else await installModel(dir, id, publish, controller.signal)
    models = await listModels(dir)
    return !controller.signal.aborted && models.some((m) => m.id === id && m.installed)
  } catch (error) {
    if (controller.signal.aborted) return false
    if (id === 'cuda') {
      refreshCuda()
      throw Error(
        t(
          'Не удалось установить CUDA. Проверьте соединение и освободите 2 ГБ на диске.',
          'Could not install CUDA. Check your connection and free up 2 GB of disk space.',
        ),
      )
    }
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
async function command(cmd: Command) {
  if (changingProtection && cmd.op !== 'snapshot') throw waitForConversion()
  if (updateInstalling && cmd.op !== 'snapshot') throw waitForUpdate()
  if (cleaningModels && cmd.op !== 'snapshot')
    throw Error(t('Дождитесь удаления моделей.', 'Wait for model cleanup to finish.'))
  if (
    usingOriginal &&
    ['chooseLibraryFolder', 'moveLibrary', 'eraseData', 'cleanupModels', 'setStartup'].includes(cmd.op)
  )
    throw Error(
      t('Управляйте основной библиотекой в Resona.', 'Manage the original library in Resona.'),
    )
  if (
    yieldingOriginal &&
    ![
      'snapshot',
      'stop',
      'stopDictation',
      'pause',
      'cancelJob',
      'keep',
      'recordingDraft',
      'discardRecording',
      'library',
      'mini',
    ].includes(cmd.op)
  )
    throw Error(t('Resona открывает основную библиотеку.', 'Resona is opening the original library.'))
  if (
    previewLibrary &&
    [
      'libraryEncryption',
      'copyLibraryPassword',
      'libraryPassword',
      'sync',
      'connectSync',
      'copyPhrase',
    ].includes(cmd.op)
  )
    throw Error(
      t('Управляйте основной библиотекой в Resona.', 'Manage the original library in Resona.'),
    )
  switch (cmd.op) {
    case 'setStartup':
      try {
        return login.set(cmd.enabled)
      } finally {
        loginState = login.read()
        update()
      }
    case 'startupSettings': {
      const url = startupSettingsUrl(process.platform)
      if (url) await shell.openExternal(url)
      return
    }
    case 'windowsApps':
      if (process.platform === 'win32') await shell.openExternal('ms-settings:appsfeatures')
      return
    case 'openReleaseLink': {
      const url = safeReleaseLink(cmd.url)
      if (url) await shell.openExternal(url)
      return
    }
    case 'openLibraryFolder': {
      const error = await shell.openPath(original?.root ?? vault.root)
      if (error) throw Error(error)
      return
    }
    case 'chooseLibraryFolder': {
      selectedFolder = undefined
      const result = await dialog.showOpenDialog(library, {
        title: t('Выберите папку библиотеки', 'Choose library folder'),
        properties: ['openDirectory', 'createDirectory'],
      })
      if (result.canceled || !result.filePaths[0]) return
      selectedFolder = libraryDestination(
        result.filePaths[0],
        vault.root,
        app.getPath('userData'),
        applicationDirectory,
      )
      return selectedFolder
    }
    case 'moveLibrary':
    case 'eraseData':
      return changeLibrary(cmd)
    case 'library':
      showLibrary()
      if (cmd.access) library.webContents.send('openAccess')
      return
    case 'sourcePlacement':
      return planSourceMenu()
    case 'expand':
      return resizeMini(cmd.active)
    case 'recordMode':
      if (cmd.value !== 'meeting' && cmd.value !== 'note') return
      if (!recordingEnabled(vault.prefs, cmd.value)) return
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
        recipes?.busy ||
        checkingVoice ||
        transfers.size
      )
        throw Error(
          t(
            'Дождитесь завершения записи, обработки и синхронизации.',
            'Wait for recording, processing and sync to finish.',
          ),
        )
      changingProtection = vault.setEncryption(cmd.enabled, cmd.password)
      try {
        await changingProtection
        return true
      } finally {
        changingProtection = undefined
        update()
      }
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
      showMini(false, cmd.anchor)
      return
    case 'microphone':
      return command({ op: 'settings', prefs: { micId: cmd.id } })
    case 'microphones':
      return (await captureQuery('microphones')).devices
    case 'apps':
      return (await captureQuery('list')).apps
    case 'access': {
      await request(cmd.what)
      return refreshPermissions()
    }
    case 'permissions':
      return refreshPermissions()
    case 'dictationShortcut':
      return command({
        op: 'settings',
        prefs: cmd.mode === 'handsFree' ? { handsFreeHotkey: cmd.value } : { hotkey: cmd.value },
      })
    case 'check': {
      if (recorder) throw Error('Проверка доступна после остановки записи')
      configureKeys()
      await checkAudio(vault.prefs.micId, cmd.source)
      break
    }
    case 'dismiss':
      notice = ''
      break
    case 'keyboardSettings':
      if (mac)
        await shell.openExternal('x-apple.systempreferences:com.apple.Keyboard-Settings.extension')
      return
    case 'dictate':
      return begin('dictation', [], true, 'Микрофон').state.entryId
    case 'stopDictation': {
      const dictation = currentDictation()
      if (dictation && dictation.state.entryId === cmd.id) dictation.stop()
      return
    }
    case 'captureDictation':
      if (!library.isFocused() || currentDictation()) return null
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
      if (cmd.active && (!library.isFocused() || currentDictation())) return
      editingMeetingKey = cmd.active
      configureKeys()
      shortcuts.capture(cmd.active, vault.prefs)
      return
    case 'libraryPassword':
      // Only a new, unsaved draft may cross the renderer bridge.
      if (vault.libraryProtection !== 'plain' || (vault.prefs.repo && vault.prefs.keys.passphrase))
        return
      return vault.libraryPassword()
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
      if (previewLibrary && cmd.target === 'github')
        throw Error(
          t('Управляйте основной библиотекой в Resona.', 'Manage the original library in Resona.'),
        )
      const p: Settings = {
        ...mergeProviderPreferences(vault.prefs, cmd.prefs),
        keys: { ...vault.prefs.keys, ...cmd.keys },
      }
      try {
        if (cmd.target === 'github') {
          if (p.encrypted && cmd.useLibraryPassword) p.keys.passphrase = await vault.sharedPassword()
          return { ok: true, message: await checkConnection(connection(p)) }
        }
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
        (cmd.syncProvider !== undefined && !['github', 'cloudflare'].includes(cmd.syncProvider)) ||
        (cmd.syncProvider === 'cloudflare' && typeof cmd.syncEndpoint !== 'string') ||
        typeof cmd.repo !== 'string' ||
        typeof cmd.token !== 'string' ||
        typeof cmd.passphrase !== 'string' ||
        !cmd.repo.trim() ||
        !cmd.token.trim() ||
        (cmd.encrypted && vault.libraryProtection === 'plain' && !cmd.passphrase.trim()) ||
        cmd.passphrase.length > 4096 ||
        ![cmd.encrypted, cmd.audio, cmd.autoSync, cmd.existing].every(
          (flag) => typeof flag === 'boolean',
        ) ||
        (cmd.syncMinutes !== undefined && ![2, 5, 10, 1440].includes(cmd.syncMinutes))
      )
        throw Error('Заполните настройки синхронизации')
      if (
        cmd.encrypted &&
        vault.libraryProtection !== 'plain' &&
        (!cmd.existing || !cmd.passphrase.trim())
      )
        return sync(false, { ...cmd, passphrase: await vault.sharedPassword() })
      if (cmd.encrypted && !cmd.existing) {
        const passphrase = cmd.passphrase
        if (
          !/^[A-Za-z0-9_-]{43}$/.test(passphrase) ||
          Buffer.from(passphrase, 'base64url').toString('base64url') !== passphrase
        )
          throw Error(t('Создайте пароль Resona.', 'Create a Resona password.'))
        return sync(false, { ...cmd, passphrase })
      }
      return sync(false, cmd)
    }
    case 'uiLanguage': {
      if (cmd.value !== 'ru' && cmd.value !== 'en') throw Error('Unsupported language')
      const { uiLanguage, summaryPrompt } = vault.prefs
      if (cmd.value === uiLanguage) return
      vault.settings({
        ...vault.prefs,
        uiLanguage: cmd.value,
        ...(vault.prefs.language === 'auto' &&
          speechDefaultsForLanguage(
            { ...vault.prefs, uiLanguage: cmd.value },
            new Set(models.filter((m) => m.installed).map((m) => m.id)),
          )),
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
        topicStyles: vault.prefs.topicStyles,
        recipeRuns: vault.prefs.recipeRuns,
        keys: { ...vault.prefs.keys, ...cmd.keys },
      }
      if (
        previewLibrary &&
        (p.repo || p.autoSync || p.keys.token || p.keys.passphrase || p.cliEnabled || p.markdownObjects)
      )
        throw Error(
          t(
            'Это действие недоступно в тестовом пространстве.',
            'This action is unavailable in the test workspace.',
          ),
        )
      if (
        !['system', 'dark', 'light'].includes(p.theme) ||
        !accents.includes(p.accent) ||
        typeof p.showVocabulary !== 'boolean' ||
        typeof p.voiceNotesEnabled !== 'boolean' ||
        typeof p.meetingsEnabled !== 'boolean' ||
        typeof p.quitToTray !== 'boolean' ||
        typeof p.glass !== 'boolean' ||
        !validateVocabulary(p.vocabulary) ||
        !validSectionOrder(p.sectionOrder) ||
        typeof p.showObjects !== 'boolean' ||
        typeof p.showTasks !== 'boolean' ||
        typeof p.markdownObjects !== 'boolean' ||
        typeof p.autoSync !== 'boolean' ||
        ![2, 5, 10, 1440].includes(p.syncMinutes) ||
        !validTaskStatuses(p.taskStatuses) ||
        typeof p.showCalendar !== 'boolean' ||
        typeof p.showDictations !== 'boolean' ||
        typeof p.assistantEnabled !== 'boolean' ||
        typeof p.cliEnabled !== 'boolean' ||
        !['review', 'automatic', 'off'].includes(p.objectMode) ||
        !validExcludedAnalysisTypes(p.excludedAnalysisTypes) ||
        !validProviderPreferences(p) ||
        [p.cleanupPrompt, p.analysisPrompt].some(
          (prompt) => typeof prompt !== 'string' || prompt.length > 6000,
        ) ||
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
        typeof p.meetingChosen !== 'boolean' ||
        typeof p.dictationChosen !== 'boolean' ||
        !['auto', 'ru', 'en'].includes(p.language) ||
        typeof p.listen !== 'boolean' ||
        !['instant', 'animated'].includes(p.dictationInsertion) ||
        typeof p.autoTranscribe !== 'boolean' ||
        !isMeetingModel(p.meeting)
      )
        throw Error('Проверьте выбранные настройки')
      // Other devices can supply the configuration, never the API key. Don't
      // block saving an unrelated field while a synced feature awaits its key.
      const old = vault.prefs
      if (
        p.dictationCleanup &&
        (!p.cleanupModel.trim() ||
          (!p.keys[p.cleanupProvider]?.trim() &&
            (!old.dictationCleanup ||
              p.cleanupProvider !== old.cleanupProvider ||
              !!old.keys[p.cleanupProvider]?.trim())))
      )
        throw Error(
          t(
            'Укажите модель и API-ключ для обработки диктовки.',
            'Enter a model and API key for dictation cleanup.',
          ),
        )
      validateSchedules(p, old)
      if (!validRecipes(p.recipes)) throw Error(t('Проверьте рецепты.', 'Check your recipes.'))
      const resetRecipes = recipeSettingsChanged(old, p)
      if (!p.summaryPrompt.trim() || p.summaryPrompt.length > 6000)
        throw Error('Заполните промпт выжимки в разделе «Анализ» или верните исходный текст.')
      if (p.language === 'en' && (p.dictation === 'gigaam' || p.meeting === 'gigaam'))
        throw Error(
          t('GigaAM v3 поддерживает только русский язык.', 'GigaAM v3 only supports Russian.'),
        )
      if (
        p.autoSync &&
        (!p.repo ||
          !p.keys.token ||
          (p.syncProvider === 'cloudflare' && !p.syncEndpoint) ||
          (p.encrypted && !p.keys.passphrase))
      )
        throw Error('Заполните настройки синхронизации')
      if (
        p.autoIndex &&
        !p.keys[p.provider]?.trim() &&
        (!old.autoIndex || p.provider !== old.provider || old.keys[p.provider]?.trim())
      )
        throw Error('Для автоанализа нужен ключ провайдера')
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
      if (p.glass !== vault.prefs.glass) setLibraryMaterial(p.glass)
      if (p.pinned !== vault.prefs.pinned) mini?.setAlwaysOnTop(p.pinned)
      try {
        vault.settings(p)
        if (!recordingEnabled(p, recordMode)) recordMode = p.meetingsEnabled ? 'meeting' : 'note'
        if (resetSummaries) summaries?.cancel()
        if (resetRecipes) recipes?.cancel()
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
      if (cmd.action === 'hide') closeLibrary()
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
      const selected = cmd.kind === 'meeting' ? await checkedApps({ ...cmd, name: cmd.source }) : []
      begin(
        cmd.kind,
        selected,
        cmd.mic,
        selected.length ? selected.map((app) => app.name).join(', ') : cmd.source,
      )
      return
    }
    case 'switchInput': {
      const current = recorder
      const previous = activeInput
      if (!current || !previous || current.state.entryId !== cmd.id)
        throw Error(t('Запись завершена.', 'The recording has ended.'))
      const meeting = current.state.kind === 'meeting'
      const mic = !meeting || cmd.input.mic
      const micId = mic ? (cmd.micId ?? '') : previous.micId
      if (typeof micId !== 'string' || micId.includes('\0') || typeof mic !== 'boolean')
        throw Error(t('Выберите микрофон.', 'Choose a microphone.'))
      if (mac && mic && !previous.input.mic && permissions().mic !== 'granted' && !verified.mic)
        throw Error('Разрешите микрофон в разделе «Настройки → Система»')
      const apps = meeting ? await checkedApps(cmd.input) : []
      if (current !== recorder || previous !== activeInput)
        throw Error(t('Проверьте выбранный источник звука.', 'Check the selected audio source.'))
      const pid = processIds(apps)
      if (
        mic === previous.input.mic &&
        micId === previous.micId &&
        String(pid) === String(processIds(previous.input.apps ?? []))
      )
        return true
      await current.switchInput({ pid, mic, micId })
      if (current !== recorder) return false
      activeInput = {
        input: { apps, pid: apps[0]?.pid ?? 0, name: apps[0]?.name ?? 'Весь компьютер', mic },
        micId,
      }
      update()
      return true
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
      return imports.transcribePending(meetingChoice(cmd.model))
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
        ? applicationCleanupTarget(
            app.getPath('exe'),
            app.getPath('userData'),
            mac && app.isPackaged,
            vault.root,
          )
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
        refreshCuda()
        if (bundle) {
          applicationCleanupTarget(
            app.getPath('exe'),
            app.getPath('userData'),
            mac && app.isPackaged,
            vault.root,
          )
          if (login.read().registered) login.reset()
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
      const info = models.find((m) => m.id === id)
      if (id === 'openai' || (id === 'cuda' ? !cuda : !info?.installed)) return false
      if (!!info?.borrowed !== (cmd.borrowed === true)) return false
      if (checkingVoice || jobs.busy || recorder || imports?.busy || transfers.has(id))
        throw Error(
          t('Дождитесь окончания записи и обработки.', 'Wait for recording and processing to finish.'),
        )
      cleaningModels = true
      try {
        await releaseModels()
        if (id === 'cuda') {
          const root = cudaDir(dir)
          if (existsSync(root)) await shell.trashItem(root)
          refreshCuda()
          return !existsSync(root)
        }
        // Never pass a borrowed file to the OS trash. Also opt out when a
        // local Test copy would otherwise be immediately replaced by a fallback.
        if (__RESONA_TEST_TOOLS__ && testBuild && usingOriginal) {
          await setModelDetached(dir, id, true)
        }
        if (!info?.borrowed) {
          const path = await resolveLocalModel(dir, id)
          if (path) await shell.trashItem(path)
        }
        models = await listModels(dir)
        return !models.some((m) => m.id === id && m.installed)
      } catch {
        if (info?.borrowed)
          throw Error(t('Не удалось отключить модель.', 'Could not disconnect the model.'))
        throw Error(
          t('Не удалось переместить модель в корзину.', 'Could not move the model to the trash.'),
        )
      } finally {
        cleaningModels = false
        update()
      }
    }
    case 'install': {
      const { id } = cmd
      if (quitting || (id === 'cuda' ? !cuda : !models.some((m) => m.id === id))) return false
      // Dictation and meetings can select the same model while it is downloading.
      const current = transfers.get(id)
      if (current) return current.done
      const controller = new AbortController()
      const done = installSpeechModel(id, controller)
      transfers.set(id, { controller, done })
      return done
    }
    case 'cancelJob':
      if (cmd.phase === 'transcribing' || cmd.phase === 'analyzing')
        return jobs.cancel(cmd.id, cmd.phase)
      return false
    case 'transcribe':
      if (['recording', 'importing'].includes(vault.get(cmd.id).status)) return
      jobs.enqueue(cmd.id, undefined, undefined, undefined, meetingChoice(cmd.model))
      return
    case 'index':
      if (vault.get(cmd.id).status === 'recording') return
      return jobs.index(cmd.id)
    case 'search':
      return index.search(
        vault.all(),
        vault.prefs,
        cmd.query,
        cmd.all ? Number.MAX_SAFE_INTEGER : 20,
        cmd.all ? Number.MAX_SAFE_INTEGER : 1,
      )
    case 'runRecipe':
      if (!recipes || draining || updateInstalling || changingProtection || syncing)
        throw Error(
          t('Дождитесь окончания текущей операции.', 'Wait for the current operation to finish.'),
        )
      return recipes.run(cmd.id)
    case 'ask':
      return ask(
        index,
        vault.all().filter((entry) => entry.status !== 'recording'),
        vault.prefs,
        cmd.question,
        cmd.history,
        cmd.references,
        (entryId, fileId) => vault.attachment(entryId, fileId),
        cmd.noteEdit,
      )
    case 'createAssistantDocument': {
      const saved = await createAssistantDocument(vault, cmd.document)
      update()
      return saved
    }
    case 'changeTopicType': {
      if (!vault.prefs.showObjects) return false
      if (syncing) throw Error(t('Дождитесь окончания синхронизации.', 'Wait for sync to finish.'))
      vault.changeTopicType(cmd.change, cmd.revision, jobs.analyzing)
      update()
      return true
    }
    case 'unlinkRelations': {
      if (syncing || cmd.revision !== vault.revision)
        throw Error(
          t(
            'Библиотека изменилась. Выберите связь ещё раз.',
            'The library changed. Select the link again.',
          ),
        )
      vault.unlinkRelations(cmd.pairs, jobs.analyzing)
      update()
      return true
    }
    case 'linkObject': {
      const current = vault.get(cmd.id)
      if (
        current.updatedAt !== cmd.revision ||
        current.deleted ||
        jobs.analyzing.has(cmd.id) ||
        ['processing', 'recording', 'importing'].includes(current.status) ||
        typeof cmd.linked !== 'boolean'
      )
        throw Error(
          t('Запись изменилась. Откройте её ещё раз.', 'Recording changed. Reopen it and try again.'),
        )
      const patch = linkObject(current, cmd.topicId, cmd.linked, vault.all(), vault.prefs)
      if (!patch)
        throw Error(
          t('Объект недоступен или уже связан с записью.', 'Object unavailable or already linked.'),
        )
      vault.update(cmd.id, patch)
      update()
      return true
    }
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
      const { objects, objectLinks, suggestions } = reviewObjects(
        current,
        cmd.accepted,
        cmd.rejected,
        vault.all(),
        vault.prefs,
      )
      vault.update(cmd.id, { objects, objectLinks, suggestions })
      update()
      return true
    }
    case 'createObject': {
      if (!topicValid(cmd.object)) throw Error(t('Проверьте поля объекта.', 'Check object fields.'))
      if (!topicEnabled(vault.prefs, cmd.object))
        throw Error(
          t(
            'Этот тип объектов выключен в настройках функций.',
            'This object type is disabled in Features settings.',
          ),
        )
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
      const saved = vault.put(
        {
          ...entry('note', cmd.object.title, ''),
          objectRecord: true,
          objects: [cmd.object],
          status: 'ready',
        },
        cmd.newTypes,
      )
      update()
      return saved
    }
    case 'recordingReferences':
      detailsFor(cmd.id)
      // The compact recorder only needs picker labels, never transcripts or files.
      return vault
        .all()
        .filter((e) => e.status === 'ready' && !e.deleted && e.kind !== 'dictation')
        .map(({ id, kind, dayKey, digestKey, title, status, objectRecord, objects }) => ({
          id,
          kind,
          dayKey,
          digestKey,
          title,
          status,
          objectRecord,
          objects: objects.map(({ id, type, customType, title, aliases }) => ({
            id,
            type,
            customType,
            title,
            aliases,
          })),
        }))
    case 'recordingDraft':
      return detailsFor(cmd.id).edit(cmd)
    case 'attachFiles':
      return detailsFor(cmd.id).attach(cmd.files, recorder!.state.elapsed)
    case 'pickAttachments': {
      const details = detailsFor(cmd.id)
      const parent = mini?.isFocused() ? mini : library
      const choice = await dialog.showOpenDialog(parent, {
        title: t('Прикрепить к записи', 'Attach to recording'),
        properties: ['openFile', 'multiSelections'],
      })
      if (choice.canceled) return
      return details.attach(
        choice.filePaths.map((path) => ({ path })),
        recorder?.state.elapsed ?? 0,
      )
    }
    case 'removeAttachment':
      return detailsFor(cmd.id).remove(cmd.fileId)
    case 'discardRecording': {
      const details = detailsFor(cmd.id)
      if (!recorder?.discard()) return false
      details.discard()
      await finalizingCapture
      return true
    }
    case 'attachmentPreview':
      return thumbnailURL(vault.attachment(cmd.id, cmd.fileId, true))
    case 'readMarkdownAttachment':
      return vault.readMarkdownAttachment(cmd.id, cmd.fileId)
    case 'saveMarkdownAttachment': {
      const saved = vault.saveMarkdownAttachment(cmd.id, cmd.fileId, cmd.revision, cmd.text)
      update()
      return saved
    }
    case 'exportAttachment': {
      const file = vault.get(cmd.id).objects.find((o) => o.file?.id === cmd.fileId)?.file
      if (!file) return
      const destination = await dialog.showSaveDialog(library, {
        title: t('Сохранить вложение', 'Save attachment'),
        defaultPath: join(app.getPath('downloads'), file.name.replace(/[\\/:*?"<>|]/g, '_')),
      })
      if (!destination.canceled && destination.filePath) {
        const bytes = vault.attachment(cmd.id, cmd.fileId)
        if (!bytes)
          throw Error(
            t(
              'Оригинал файла хранится на устройстве записи.',
              'The original is stored on the device that recorded it.',
            ),
          )
        await writeFile(destination.filePath, bytes, { mode: 0o600 })
        return true
      }
      return false
    }
    case 'openLink': {
      const url = vault.get(cmd.id).objects.find((o) => o.id === cmd.topicId && o.type === 'link')?.url
      if (validWebLink(url)) return shell.openExternal(new URL(url).href)
      return false
    }
    case 'openWebLink': {
      if (validWebLink(cmd.url)) return shell.openExternal(new URL(cmd.url).href)
      return false
    }
    case 'save': {
      const old = vault.get(cmd.id)
      if (old.status === 'recording') return false
      if (old.updatedAt !== cmd.revision)
        throw Error('Запись обновилась на другом устройстве. Скопируйте черновик перед закрытием.')
      const { title, description, notes, segments, objects, createdAt, endedAt } = {
        ...old,
        ...cmd.patch,
      }
      if (
        objects.some(
          (obj) =>
            !topicEnabled(vault.prefs, obj) &&
            !old.objects.some(
              (previous) =>
                previous.id === obj.id &&
                previous.type === obj.type &&
                previous.customType === obj.customType,
            ),
        )
      )
        throw Error(
          t(
            'Этот тип объектов выключен в настройках функций.',
            'This object type is disabled in Features settings.',
          ),
        )
      const patch: Partial<Entry> = {
        title,
        ...(title !== old.title ? { titleSource: 'manual' as const } : {}),
        description,
        ...(description !== old.description ? { descriptionSource: 'manual' as const } : {}),
        notes,
        segments,
        objects,
        createdAt,
        endedAt,
      }
      const updatesLinks =
        cmd.unlinkRelations?.length ||
        old.objects.some((o) => !objects.some((next) => next.id === o.id))
      if (updatesLinks && syncing)
        throw Error(t('Дождитесь окончания синхронизации.', 'Wait for sync to finish.'))
      const saved = updatesLinks
        ? vault.unlinkRelations(cmd.unlinkRelations ?? [], jobs.analyzing, {
            id: cmd.id,
            patch,
            newTypes: cmd.newTypes,
          })
        : vault.update(cmd.id, patch, cmd.newTypes)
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
      if (vault.get(cmd.id).objectRecord) {
        if (syncing) throw Error(t('Дождитесь окончания синхронизации.', 'Wait for sync to finish.'))
        vault.unlinkRelations([], jobs.analyzing, { id: cmd.id, remove: true })
      } else vault.remove(cmd.id)
      break
    }
  }
  update()
}
async function resetMacPermission(resource: string) {
  await new Promise<void>((resolve, reject) => {
    execFile('/usr/bin/tccutil', ['reset', resource, appId], { timeout: 8000 }, (err) => {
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
    })
  })
}
async function startup() {
  if (testBuild) {
    const running = regularInstanceProbe(originalProfile)
    if (usingOriginal) {
      releaseOriginal = claimOriginal(originalProfile, running)
      previewLibrary = !releaseOriginal
      if (releaseOriginal) app.once('will-quit', releaseOriginal)
    }
    const stopWatching = watchRegularInstance(originalProfile, setShortcutPriority, running)
    app.once('will-quit', stopWatching)
  } else await waitForOriginal(profile)
  const systemLanguage =
    app.commandLine.getSwitchValue('lang') || app.getPreferredSystemLanguages()[0] || app.getLocale()
  openingLanguage = /^ru(?:[-_]|$)/i.test(systemLanguage) ? 'ru' : 'en'
  setUiLanguage(openingLanguage)
  dir = join(app.getPath('userData'), 'models')
  loginState = login.read()
  await updates.restore()
  let root = ''
  if (usingOriginal) {
    try {
      original = selectedLibrary(profile, originalProfile)
      if (!original) throw Error(t('Выберите библиотеку заново.', 'Select the library again.'))
      root = original.root
      openingProtection = Vault.protection(root)
      configureModelFallback(dir, original.models)
      setupAccess = false
    } catch (error) {
      startupError = errorText(error)
    }
  } else {
    // Explicit test profiles must never share the user's Documents library.
    root = libraryLocation(
      app.getPath('userData'),
      isolatedProfile ? undefined : app.getPath('documents'),
    )
    openingProtection = Vault.protection(root)
    if (Vault.isNew(root) || process.argv.includes('--onboarding')) bootPhase = 'setup'
    try {
      const marker = JSON.parse(
        readFileSync(join(app.getPath('userData'), 'installation.json'), 'utf8'),
      )
      if (marker.pendingAccess === true) {
        bootPhase = 'setup'
        setupAccess = true
        setupMicId = typeof marker.micId === 'string' ? marker.micId : undefined
        setupHotkey = initialDictationShortcut(
          marker.hotkey,
          process.platform,
          !!marker.handsFreeHotkey,
        )
        setupHandsFreeHotkey = initialHandsFreeShortcut(marker.handsFreeHotkey, setupHotkey)
      }
      openingLanguage = marker.language === 'ru' ? 'ru' : 'en'
      setUiLanguage(openingLanguage)
      // Installations through 0.1.20 have a setup marker but no app version.
      // Wait until the library is unlocked and setup is complete to consume it.
      pendingReleaseNotes =
        bootPhase === 'opening' &&
        !setupAccess &&
        (typeof marker.appVersion !== 'string' ||
          compareVersions(app.getVersion(), marker.appVersion) > 0)
    } catch {
      bootPhase = 'setup'
    }
  }

  ipcMain.handle('resona', async (e, cmd: Command) => {
    if (
      ![library.webContents, mini?.webContents].includes(e.sender) ||
      e.senderFrame !== e.sender.mainFrame
    )
      throw Error('Неизвестное окно')
    if (changingProtection && cmd.op !== 'snapshot') throw waitForConversion()
    if (updateInstalling && cmd.op !== 'snapshot' && !(cmd.op === 'updates' && cmd.action === 'status'))
      throw waitForUpdate()
    if (
      shortcutsReserved &&
      (cmd.op === 'captureDictation' ||
        cmd.op === 'captureKeys' ||
        ((cmd.op === 'access' || cmd.op === 'repairAccess') && cmd.what === 'keys'))
    )
      return null
    if (__RESONA_TEST_TOOLS__ && (cmd.op === 'switchWorkspace' || cmd.op === 'testWorkspace')) {
      if (!testBuild || e.sender !== library.webContents) return false
      if (cmd.op === 'switchWorkspace' && typeof cmd.preview !== 'boolean') return false
      if (
        cmd.op === 'testWorkspace' &&
        (!library.isFocused() || usingOriginal || !setupComplete() || cmd.confirmed !== true)
      )
        return false
      if (
        recorder ||
        finalizingCapture ||
        jobs?.busy ||
        syncing ||
        imports?.busy ||
        summarizing ||
        recipes?.busy ||
        checkingVoice ||
        transfers.size ||
        cleaningModels ||
        unlocking ||
        draining ||
        quitting ||
        ['verifying', 'installing'].includes(updates.state.phase)
      )
        throw Error(
          t('Дождитесь окончания записи и обработки.', 'Wait for recording and processing to finish.'),
        )
      if (cmd.op === 'testWorkspace') {
        if (cmd.action === 'onboarding') {
          vault.settings({ ...vault.prefs, onboarded: false, modelsReviewed: false })
        } else if (cmd.action === 'resetAccess') {
          if (!(await updates.clearCache())) throw waitForUpdate()
          if (mac && app.isPackaged) {
            for (const resource of ['Microphone', 'ScreenCapture', 'Accessibility', 'ListenEvent'])
              await resetMacPermission(resource)
          }
          await testUpdateAccess?.clear()
        } else return false
      } else selectLibrary(profile, originalProfile, cmd.preview)
      app.relaunch()
      app.quit()
      return true
    }
    if (cmd.op === 'discardRecording' && !BrowserWindow.fromWebContents(e.sender)?.isVisible())
      return false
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
    if (
      (cmd.op === 'install' || cmd.op === 'removeModel' || cmd.op === 'cancelInstall') &&
      cmd.id === 'cuda' &&
      e.sender !== library.webContents
    )
      return false
    if (cmd.op === 'permissionSettings') {
      if (
        e.sender !== library.webContents ||
        !['mic', 'system', 'keys'].includes(cmd.what) ||
        (cmd.what === 'keys' && shortcutsReserved)
      )
        return
      return openAccessSettings(cmd.what)
    }
    if (cmd.op === 'repairAccess' || (cmd.op === 'restart' && !startupError)) {
      if (!mac || e.sender !== library.webContents || !library.isFocused()) return false
      if (
        recorder ||
        jobs?.busy ||
        jobs?.analyzing.size ||
        changingProtection ||
        summarizing ||
        recipes?.busy ||
        syncing ||
        imports?.busy ||
        checkingVoice ||
        transfers.size
      )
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
      const freshAudio = await refreshPermissions(what === 'keys' ? 'repairKeys' : 'panel')
      if (recorder || draining || updateInstalling || !library.isFocused()) return false
      const access = permissions()
      if (what === 'keys' ? access.keys : access[what] === 'granted' || verified[what]) {
        return true
      }
      // Only reset the exact pane the user confirmed, after a fresh denial.
      // A stale Chromium result or a failed helper is never sufficient.
      if (
        what === 'keys'
          ? !access.issue || access.issue === 'failed' || access.issue !== cmd.issue
          : !freshAudio || access[what] !== 'denied'
      )
        throw Error(t('Проверьте доступ ещё раз.', 'Check access again.'))
      const resource =
        what === 'keys'
          ? access.issue === 'input'
            ? 'ListenEvent'
            : 'Accessibility'
          : what === 'system'
            ? 'ScreenCapture'
            : 'Microphone'
      await resetMacPermission(resource)
      await request(what, true)
      await refreshPermissions()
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
          if (error instanceof PasswordError && recovering) return false
          if (error instanceof KeyStoreUnavailable || error instanceof PasswordError)
            bootPhase = 'locked'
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
      } else if (cmd.op === 'access' || cmd.op === 'permissions') {
        if (cmd.op === 'access') await request(cmd.what)
        return refreshPermissions()
      } else if (cmd.op === 'check') {
        if (cmd.source) await checkAudio(setupMicId ?? '', cmd.source)
        else await Promise.all([checkAudio(setupMicId ?? ''), checkSetupKeys()])
      } else if (cmd.op === 'initialize') {
        openingLanguage = cmd.language === 'en' ? 'en' : 'ru'
        if (bootPhase === 'setup')
          pendingSetup = {
            language: openingLanguage,
            skip: cmd.skip === true,
            goal: cmd.goal === 'dictation' || cmd.goal === 'combined' ? cmd.goal : undefined,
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
      return shell.openExternal(
        'https://github.com/' + (testBuild ? testRepo : 'davidyich/resona') + '/blob/main/' + file,
      )
    }
    if (__RESONA_TEST_TOOLS__ && cmd.op === 'testUpdateAccess') {
      if (!testUpdateAccess || e.sender !== library.webContents || !setupComplete()) return
      if (cmd.action === 'status') return testUpdateAccess.saved
      if (cmd.action === 'create')
        return shell.openExternal('https://github.com/settings/personal-access-tokens/new')
      if (cmd.action !== 'save' && cmd.action !== 'clear') return
      if (!(await updates.clearCache())) throw waitForUpdate()
      if (cmd.action === 'save') await testUpdateAccess.save(cmd.token)
      else await testUpdateAccess.clear()
      return true
    }
    if (cmd.op === 'updates') {
      if (e.sender !== library.webContents || !setupComplete()) return
      return updateCommand(cmd)
    }
    if (cmd.op === 'snapshot') {
      if (mini?.webContents === e.sender) return snapshot(true)
      return libraryUpdates.next(snapshot(), true)
    }
    if (
      ([
        'ask',
        'search',
        'linkObject',
        'unlinkRelations',
        'reviewObjects',
        'createObject',
        'dropFiles',
      ].includes(cmd.op) ||
        cmd.op === 'changeTopicType' ||
        cmd.op === 'setStartup' ||
        cmd.op === 'startupSettings' ||
        cmd.op === 'windowsApps' ||
        cmd.op === 'openReleaseLink' ||
        cmd.op === 'openLibraryFolder' ||
        cmd.op === 'chooseLibraryFolder' ||
        cmd.op === 'moveLibrary' ||
        cmd.op === 'eraseData' ||
        cmd.op === 'cleanupModels' ||
        cmd.op === 'libraryEncryption' ||
        cmd.op === 'exportAttachment' ||
        cmd.op === 'readMarkdownAttachment' ||
        cmd.op === 'saveMarkdownAttachment' ||
        cmd.op === 'openLink' ||
        cmd.op === 'connectSync' ||
        cmd.op === 'copyPhrase' ||
        cmd.op === 'copyLibraryPassword' ||
        cmd.op === 'libraryPassword' ||
        cmd.op === 'probe' ||
        (__RESONA_TEST_TOOLS__ && usingOriginal && cmd.op === 'install') ||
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

// Squirrel closes windows before before-quit. Drain first for both quit paths
// so the close-to-tray handler never hides a window midway through installation.
let draining: Promise<void> | undefined
function prepareQuit() {
  return (draining ??= (async () => {
    summaries?.cancel()
    recipes?.cancel()
    stopCLI?.()
    index.clear()
    shortcuts.unregister()
    keys.stop()
    recorder?.stop()
    const pending = Array.from(transfers.values(), ({ controller, done }) => {
      controller.abort()
      return done
    })
    await Promise.allSettled([
      changingProtection,
      imports.stop(),
      finalizingCapture,
      closeSpeech(),
      updates.cancel(),
      ...pending,
    ])
    quitting = true
  })())
}

async function openLibrary(root: string, setup?: SetupChoice, password?: string) {
  const first = Vault.isNew(root)
  vault =
    original && previewLibrary
      ? await Vault.preview(original, profile, safeStorage, password)
      : await Vault.open(root, safeStorage, password, testBuild ? profile : undefined)
  if (setup) {
    const old = vault.prefs
    vault.settings({
      ...old,
      ...onboardingFeatures(setup.goal),
      onboarded: true,
      modelsReviewed: setup.skip,
      // An existing library keeps the user's explicit model, even on a UI language change.
      meeting: first ? recommendedMeeting(setup.language) : old.meeting,
      dictation: first ? recommendedDictation(setup.language) : old.dictation,
      autoTranscribe: first ? false : old.autoTranscribe,
      uiLanguage: setup.language,
      hotkey: setup.hotkey ?? old.hotkey,
      handsFreeHotkey: setup.handsFreeHotkey ?? old.handsFreeHotkey,
      micId: setup.micId ?? old.micId,
    })
    if (vault.prefs.micId !== (setupMicId ?? '')) verified.mic = signal.mic = false
    rememberInstall(vault.prefs.uiLanguage)
  }
  if (vault.passwordLinkFailed)
    notice = t(
      'Не удалось объединить пароли. Повторите синхронизацию в разделе «Данные».',
      'Could not link the passwords. Retry sync under Data.',
    )
  if (!usingOriginal) rememberLibrary(profile, root)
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
  refreshCuda()
  keys = new Keys(keyEvent)
  jobs = new Jobs(vault, dir, update, alertUser, (data) => {
    broadcast('progress', data)
    overlay.progress(data)
    syncCompactProgress()
  })
  imports = new ImportQueue(vault, jobs, refreshImport, alertUser)
  setLibraryMaterial(vault.prefs.glass)
  trayStatus()
  nativeTheme.on('updated', trayStatus)
  update()
  app.on('before-quit', (event) => {
    if (quitting) return
    event.preventDefault()
    if (!draining && !updateInstalling) void prepareQuit().then(() => app.quit())
  })
  configureKeys()
  try {
    shortcuts.apply(vault.prefs)
  } catch (err) {
    alertUser(errorText(err))
  }
  configureCLI()
  const check = () => {
    if (setupComplete() && syncSchedule.due(vault.prefs, Date.now())) void sync(true)
  }
  check()
  setInterval(check, 1000).unref()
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
      !updateInstalling &&
      !changingProtection &&
      setupComplete() &&
      !syncing &&
      !recorder &&
      !jobs.analyzing.size
    ) {
      void summaries?.tick()
      void recipes?.tick()
    }
  }
  recipes = new Recipes(vault, update, alertUser)
  checkSummaries()
  setInterval(checkSummaries, 60000).unref()
}
