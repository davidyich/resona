import { _electron as electron } from 'playwright'
import { strict as assert } from 'node:assert'
import { execFileSync } from 'node:child_process'
import { tmpdir, release } from 'node:os'
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { gunzipSync } from 'node:zlib'
import { setTimeout as delay } from 'node:timers/promises'
import { resolve, join } from 'node:path'

// The default smoke test needs neither a microphone nor downloaded ASR weights.
const windows = process.platform === 'win32'
const hosted =
  process.env.GITHUB_ACTIONS === 'true' && process.env.RUNNER_ENVIRONMENT === 'github-hosted'
const executablePath = resolve(
  windows
    ? 'release/win-unpacked/Resona.exe'
    : 'release/mac.noindex/mac-arm64/Resona.app/Contents/MacOS/Resona',
)
const profile = mkdtempSync(join(tmpdir(), 'resona-smoke-'))
const launch = (guarded = false) =>
  electron.launch({
    executablePath,
    args: ['--lang=en-US', '--user-data-dir=' + profile, ...(guarded ? ['--onboarding'] : [])],
    timeout: 45000,
  })
async function libraryWindow(application) {
  const deadline = Date.now() + 45000
  do {
    const page = application.windows().find((window) => window.url().endsWith('#library'))
    if (page) {
      page.setDefaultTimeout(15000)
      return page
    }
    await delay(100)
  } while (Date.now() < deadline)
  throw Error('Library window did not appear after the startup splash')
}
// Only an ephemeral hosted Windows user exercises the real OS store.
const testDPAPI = windows && hosted
async function mockKeyStore(application, allowed = false) {
  await application.evaluate(
    ({ safeStorage, clipboard }, { allowed, testDPAPI }) => {
      globalThis.__resonaSmokeKeyStoreCalls = []
      globalThis.__resonaSmokeClipboard = ''
      clipboard.writeText = async (text) => {
        globalThis.__resonaSmokeClipboard = text
      }
      clipboard.readText = async () => globalThis.__resonaSmokeClipboard
      clipboard.clear = async () => {
        globalThis.__resonaSmokeClipboard = ''
      }
      if (testDPAPI) {
        // Preserve the original bindings before setting up the denial test.
        globalThis.__dpapi ??= Object.fromEntries(
          ['isAsyncEncryptionAvailable', 'encryptStringAsync', 'decryptStringAsync'].map((name) => [
            name,
            safeStorage[name].bind(safeStorage),
          ]),
        )
        if (allowed) {
          Object.assign(safeStorage, globalThis.__dpapi)
          return
        }
      }
      const access = (name) => {
        globalThis.__resonaSmokeKeyStoreCalls.push(name)
        if (!allowed) throw Error('Test OS key store unavailable')
      }
      const encode = (text) => {
        access('encrypt')
        return Buffer.from('resona-smoke-fake:' + Buffer.from(text).toString('base64'))
      }
      const decode = (bytes) => {
        access('decrypt')
        const text = Buffer.from(bytes).toString()
        if (!text.startsWith('resona-smoke-fake:')) throw Error('Unexpected non-test key envelope')
        return Buffer.from(text.slice('resona-smoke-fake:'.length), 'base64').toString()
      }
      safeStorage.isEncryptionAvailable = () => {
        access('available')
        return true
      }
      safeStorage.isAsyncEncryptionAvailable = async () => {
        access('available')
        return true
      }
      safeStorage.encryptString = encode
      safeStorage.encryptStringAsync = async (text) => encode(text)
      safeStorage.decryptString = decode
      safeStorage.decryptStringAsync = async (bytes) => ({
        result: decode(bytes),
        shouldReEncrypt: false,
      })
    },
    { allowed, testDPAPI },
  )
}
const denyKeyStore = (application) => mockKeyStore(application, false)
async function resumeGuardedLibrary(page) {
  await page.locator('.welcome').waitFor()
  await page.evaluate(() => window.resona.invoke({ op: 'initialize', skip: true, language: 'en' }))
}
async function assertNoKeyStore(application) {
  assert.deepEqual(await application.evaluate(() => globalThis.__resonaSmokeKeyStoreCalls), [])
}
let app
try {
  const path = join(profile, 'sample.m4a')
  const ffmpeg = resolve(windows ? 'native/bin/ffmpeg.exe' : 'native/bin/ffmpeg')
  execFileSync(ffmpeg, ['-v', 'error', '-f', 'lavfi', '-i', 'sine=frequency=440:duration=2', path])
  const expected = execFileSync(ffmpeg, [
    '-v',
    'error',
    '-i',
    path,
    '-map',
    '0:a:0',
    '-vn',
    '-f',
    's16le',
    '-ar',
    '16000',
    '-ac',
    '1',
    'pipe:1',
  ])
  console.log('Reference PCM samples', expected.length / 2)
  app = await launch()
  const actualProfile = await app.evaluate(({ app }) => app.getPath('userData'))
  assert.equal(realpathSync(actualProfile), realpathSync(profile))
  await denyKeyStore(app)
  const page = await libraryWindow(app)
  await page.locator('.welcome').waitFor()
  await page.locator('.toolbar').getByRole('combobox', { name: 'Interface language' }).waitFor()
  await page.getByRole('button', { name: 'Set up', exact: true }).click()
  await page.getByRole('heading', { name: 'Permissions' }).waitFor()
  await page.locator('.toolbar').getByRole('combobox', { name: 'Interface language' }).click()
  await page.getByRole('option', { name: 'Русский' }).click()
  await page.getByRole('heading', { name: 'Разрешения' }).waitFor()
  console.log('First launch in English, switched to Russian')
  const master = join(profile, 'vault', 'master.key')
  if (windows) {
    const boot = () => page.evaluate(() => window.resona.invoke({ op: 'boot' }))
    assert.equal((await boot()).prefs.hotkey, 'Control+Meta')
    assert.equal((await boot()).prefs.handsFreeHotkey, 'Alt+KeyD')
    await page.evaluate(() => window.resona.invoke({ op: 'dictationShortcut', value: 'Alt+KeyJ' }))
    assert.equal((await boot()).prefs.hotkey, 'Alt+KeyJ')
    await page.evaluate(() =>
      window.resona.invoke({ op: 'dictationShortcut', mode: 'handsFree', value: 'Control+KeyJ' }),
    )
    assert.equal((await boot()).prefs.handsFreeHotkey, 'Control+KeyJ')
  }
  if (windows && hosted) {
    await page.getByText('Проверить звук', { exact: true }).click()
    await page.getByText('Работает', { exact: true }).waitFor()
    console.log('Windows dictation listener checked before library creation')
  }
  assert.equal(existsSync(master), false, 'Audio setup must not create an encryption key')
  assert.equal(await page.evaluate(() => window.resona.invoke({ op: 'snapshot' })), undefined)
  // Fresh libraries stay plain on both platforms, even when the OS key store is unavailable.
  await page.getByRole('button', { name: 'Продолжить', exact: true }).click()
  await page.getByRole('heading', { name: 'Модели речи' }).waitFor()
  const resources = await app.evaluate(() => process.resourcesPath)
  if (process.platform === 'darwin') {
    const dylib = join(resources, 'bin', 'libresona_audio.dylib')
    const id = execFileSync('otool', ['-D', dylib], { encoding: 'utf8' }).trim().split('\n').at(-1)
    assert.equal(id, '@rpath/libresona_audio.dylib', 'Avoid build paths in the Mach-O install name')
  }
  assert.ok(
    !readdirSync(resources, { recursive: true }).some((path) =>
      /\.(gguf|onnx|safetensors)$/i.test(path),
    ),
  )
  const before = await page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
  assert.ok(!before.models.some((m) => m.id !== 'openai' && m.installed))
  assert.deepEqual(before.downloads, {})
  if (windows) {
    assert.equal(before.prefs.hotkey, 'Alt+KeyJ')
    assert.equal(before.prefs.handsFreeHotkey, 'Control+KeyJ')
  }
  assert.equal(before.libraryProtection, 'plain')
  assert.equal(existsSync(master), false)
  await assertNoKeyStore(app)
  assert.equal(before.prefs.theme, 'system')
  assert.equal(before.prefs.glass, false)
  assert.equal(before.prefs.accent, 'blue')
  assert.equal(before.prefs.autoSync, false)
  assert.equal(before.prefs.repo, '')
  assert.equal(
    await page.getByRole('combobox', { name: 'Модель расшифровки' }).innerText(),
    'Выбрать позже',
  )
  assert.equal(existsSync(join(profile, 'models')), false)
  await page.getByRole('button', { name: 'Пропустить', exact: true }).click()
  await page.locator('aside').waitFor()
  assert.equal(await page.locator('.release-notes').count(), 0, 'No changelog during onboarding')
  assert.equal(existsSync(join(profile, 'models')), false)
  console.log('No bundled weights or first-run downloads without confirmation')
  assert.equal(existsSync(master), false)
  await page.evaluate(async () => {
    window.received = []
    window.unwatch = window.resona.onState((state) =>
      window.received.push({
        records: state.entries?.map((e) => e.id),
        media: state.media,
        listening: state.prefs.listen,
      }),
    )
    await window.resona.invoke({ op: 'settings', prefs: { listen: false } })
  })
  await page.waitForFunction(() => window.received.some((s) => !s.listening && !s.records && !s.media))
  await app.evaluate(({ dialog }, source) => {
    dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [source] })
  }, path)
  await page.keyboard.press(windows ? 'Control+k' : 'Meta+k')
  assert.equal(await page.locator('.library-input').count(), 0)
  await page.getByRole('button', { name: 'Импорт', exact: true }).click()
  await page.getByText('Ожидает расшифровки', { exact: true }).waitFor()
  await page.locator('.list-item').getByText('Импортировано', { exact: true }).waitFor()
  await page.locator('.library-input').waitFor()
  const item = await page.evaluate(
    async () => (await window.resona.invoke({ op: 'snapshot' })).entries[0],
  )
  console.log('Imported', item.duration, 'ms', item.status, item.message, item.tracks)
  assert.ok(expected.length >= 1900 * 32 && expected.length < 2250 * 32)
  assert.equal(item.status, 'pending')
  assert.equal(
    (await page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))).prefs.autoTranscribe,
    false,
  )
  assert.equal(item.duration, expected.length / 32)
  assert.equal(item.tracks.length, 1)
  await page.locator('aside').getByText('Календарь').click()
  await page.locator('.calendar-event').click()
  await page.locator('.rd-player').waitFor()
  const playback = await app.evaluate(async ({ net }, id) => {
    const response = await net.fetch('resona-audio://' + id + '/mix')
    return Array.from(new Uint8Array(await response.arrayBuffer()).slice(44))
  }, item.id)
  assert.ok(Buffer.from(playback).equals(expected), 'Plain playback must match decoded samples')
  const vault = join(profile, 'vault')
  function assertStorage(encrypted) {
    assert.equal(existsSync(master), encrypted)
    for (const name of ['settings', item.id]) {
      assert.equal(existsSync(join(vault, name + '.json')), !encrypted)
      assert.equal(existsSync(join(vault, name + '.box')), encrypted)
    }
    for (const track of item.tracks) {
      assert.equal(existsSync(join(vault, item.id, track.name)), !encrypted)
      assert.equal(existsSync(join(vault, item.id, track.name + '.box')), encrypted)
    }
  }
  assertStorage(false)
  await page.waitForFunction(
    (id) => window.received.some((s) => s.records?.includes(id) && s.media.includes(id)),
    item.id,
  )
  await page.evaluate(() => window.unwatch())
  await assertNoKeyStore(app)
  // Use real pointer clicks to exercise the popover above the recording dock.
  const sourceTrigger = page.getByRole('button', { name: 'Настроить звук встречи' })
  await sourceTrigger.click()
  const audio = page.getByRole('dialog', { name: 'Источники звука' })
  const entire = audio.getByRole('button', { name: 'Весь компьютер' })
  const fullMic = audio.getByRole('combobox', { name: 'Микрофон' })
  await entire.click()
  assert.equal(await entire.getAttribute('aria-pressed'), 'true')
  await fullMic.click()
  await page.getByRole('option', { name: 'Не использовать микрофон', exact: true }).click()
  // Closing a nested Select must keep the sources dialog open.
  assert.equal(await audio.isVisible(), true)
  await page.keyboard.press('Escape')
  await audio.waitFor({ state: 'hidden' })
  assert.equal(await sourceTrigger.evaluate((button) => document.activeElement === button), true)
  await sourceTrigger.click()
  assert.equal(await fullMic.textContent(), 'Системный по умолчанию')
  await fullMic.click()
  await page.getByRole('option', { name: 'Не использовать микрофон', exact: true }).click()
  await audio.getByRole('button', { name: 'Готово' }).click()
  const visible = () =>
    app.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows()
        .filter((w) => w.isVisible())
        .map((w) => new URL(w.webContents.getURL()).hash),
    )
  await page.getByRole('button', { name: 'Свернуть в панель' }).click()
  const mini =
    app.windows().find((w) => w.url().endsWith('#mini')) || (await app.waitForEvent('window'))
  await mini.locator('.floating').waitFor()
  await mini.waitForFunction(() => !document.hidden)
  assert.deepEqual(await visible(), ['#mini'])
  const fullBarWidth = await mini.evaluate(() => innerWidth)
  const materialSupported =
    (await app.evaluate(({ nativeTheme }) => !nativeTheme.prefersReducedTransparency)) &&
    (!windows || Number(release().split('.')[2]) >= 22621)
  await mini.evaluate(() => window.resona.invoke({ op: 'settings', prefs: { glass: true } }))
  await mini.waitForFunction(() => document.documentElement.dataset.glass === 'true')
  if (materialSupported) await mini.locator('.recorder.floating[data-material]').waitFor()
  await mini.getByRole('button', { name: 'Настроить звук встречи' }).click()
  if (materialSupported) await mini.locator('.audio-sources[data-material]').waitFor()
  await mini.evaluate(() => window.resona.invoke({ op: 'settings', prefs: { glass: false } }))
  await mini.waitForFunction(
    () =>
      document.documentElement.dataset.glass === 'false' && !document.querySelector('[data-material]'),
  )
  // Returning from a shaped acrylic window must preserve the open picker and its controls.
  await mini.getByRole('button', { name: 'Готово' }).waitFor()

  const microphone = mini.getByRole('combobox', { name: 'Микрофон' })
  await microphone.waitFor()
  // The popover scales in. Compare both controls at rest, including with reduced motion.
  await mini.getByRole('dialog', { name: 'Источники звука' }).evaluate(async (dialog) => {
    await Promise.all(dialog.getAnimations().map((animation) => animation.finished))
  })
  const [picker, done] = await Promise.all([
    microphone.boundingBox(),
    mini.getByRole('button', { name: 'Готово' }).boundingBox(),
  ])
  assert.ok(picker && done && picker.x + picker.width <= done.x)
  assert.equal(picker.height, 34)
  assert.equal(picker.height, done.height)
  assert.ok(Math.abs(picker.y - done.y) <= 1)
  assert.equal(await microphone.textContent(), 'Не использовать микрофон')
  await microphone.click()
  const defaultMic = mini.getByRole('option', { name: 'Системный по умолчанию', exact: true })
  await defaultMic.waitFor()
  await mini.keyboard.press('Escape')
  await defaultMic.waitFor({ state: 'hidden' })
  assert.equal(await microphone.isVisible(), true, 'Escape must close only the nested microphone list')
  await microphone.click()
  await defaultMic.click()
  await mini.getByRole('button', { name: 'Готово' }).click()
  await mini.getByRole('button', { name: 'Заметка' }).click()
  await mini.getByRole('button', { name: 'Развернуть приложение' }).click()
  await page.waitForFunction(() => !document.hidden)
  assert.deepEqual(await visible(), ['#library'])
  await page.locator('.rd-player').waitFor()
  await page.getByRole('button', { name: 'Записать заметку' }).waitFor()
  await page.locator('aside').getByRole('button', { name: 'Настройки', exact: true }).click()
  const settingsTab = (name) => page.locator('.tabs').getByText(name, { exact: true })
  const dictationToggle = page.locator('.access-permissions').getByRole('switch', { name: 'Диктовка' })
  await dictationToggle.waitFor()
  assert.equal(await dictationToggle.getAttribute('aria-checked'), 'false')
  assert.equal(await page.locator('.dictation-bindings,.fn-advice').count(), 0)
  await dictationToggle.click()
  await page.locator('.dictation-bindings').waitFor()
  assert.equal((await page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))).prefs.listen, true)
  assert.equal(await page.locator('.dictation-bindings .key-entry').count(), 2)
  await dictationToggle.click()
  await page.locator('.dictation-bindings').waitFor({ state: 'detached' })
  assert.equal(
    (await page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))).prefs.listen,
    false,
  )
  await settingsTab('Голос').click()
  // Even a preselected default can be missing after skipping setup.
  const speechModels = page.locator('.voice-pickers')
  const confirmation = page.getByRole('dialog', { name: 'Скачать модель?' })
  for (const name of ['Диктовка', 'Встречи и заметки']) {
    const picker = speechModels.getByRole('combobox', { name, exact: true })
    const previous = await picker.innerText()
    await picker.click()
    await page.keyboard.press('Enter')
    await confirmation.waitFor()
    assert.ok((await confirmation.innerText()).includes(previous))
    await page.keyboard.press('Escape')
    await confirmation.waitFor({ state: 'detached' })
    assert.equal(await picker.innerText(), previous)
  }
  assert.deepEqual((await page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))).downloads, {})
  assert.equal(existsSync(join(profile, 'models')), false)
  // The compact window selected Note before we switched to the library.
  // Turning notes off must reset that choice in both renderers and in the main process.
  const voiceNotes = page.getByRole('switch', { name: 'Голосовые заметки' })
  await voiceNotes.click()
  await page.getByRole('button', { name: 'Записать встречу' }).waitFor()
  await page.getByRole('button', { name: 'Свернуть в панель' }).click()
  await mini.waitForFunction(() => !document.hidden)
  await mini.getByRole('button', { name: 'Записать встречу' }).waitFor()
  assert.equal(await mini.locator('.recorder .segments').count(), 0)
  await mini.waitForFunction((width) => innerWidth < width, fullBarWidth)
  const narrowWidth = await mini.evaluate(() => innerWidth)
  const barPosition = () =>
    mini.locator('.floating').evaluate((bar) => {
      const { x, y, width } = bar.getBoundingClientRect()
      return [window.screenX + x, window.screenY + y, width].map(Math.round)
    })
  const beforeMenu = await barPosition()
  await mini.getByRole('button', { name: 'Настроить звук встречи' }).click()
  await mini.getByRole('dialog', { name: 'Источники звука' }).waitFor()
  assert.deepEqual(await barPosition(), beforeMenu, 'The menu must not move the compact bar')
  await mini.keyboard.press('Escape')
  await mini.waitForFunction((width) => innerWidth === width, narrowWidth)
  assert.deepEqual(await barPosition(), beforeMenu, 'Closing the menu must preserve the bar position')
  await mini.evaluate(() => window.resona.invoke({ op: 'recordMode', value: 'note' }))
  await mini.getByRole('button', { name: 'Развернуть приложение' }).click()
  await page.waitForFunction(() => !document.hidden)
  assert.equal(
    (await page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))).recordMode,
    'meeting',
  )
  await voiceNotes.click()
  await page.getByRole('button', { name: 'Заметка', exact: true }).waitFor()
  assert.equal(await settingsTab('Синхронизация').count(), 0)
  await settingsTab('Данные').click()
  const syncFields = page.locator('.sync-settings')
  await syncFields.waitFor()
  const layout = await syncFields.evaluate((el) => {
    const nodes = el.querySelectorAll(
      'input,button.icon,button.toggle,button[role="combobox"],.sync-submit-buttons button',
    )
    return {
      heights: [...nodes].map((e) => e.getBoundingClientRect().height),
      overflow: el.scrollWidth - el.clientWidth,
    }
  })
  assert.ok(layout.heights.length >= 6 && layout.heights.every((h) => h === 34), JSON.stringify(layout))
  assert.ok(layout.overflow <= 1)
  assert.ok((await page.locator('.sync-state').getAttribute('aria-label')).includes('Без шифрования'))
  const archiveBefore = await page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
  assert.equal(archiveBefore.keys.passphrase, false)
  await page.getByRole('button', { name: 'Создать пароль', exact: true }).click()
  const draftPassword = await page.locator('input[aria-label="Пароль архива"]').inputValue()
  assert.ok(/^[A-Za-z0-9_-]{43}$/.test(draftPassword), 'Expected a temporary generated password')
  assert.equal(
    (await page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))).keys.passphrase,
    false,
  )
  await assertNoKeyStore(app)
  await page.getByRole('button', { name: 'Как подключить' }).click()
  await page.getByRole('dialog', { name: 'Другое устройство или агент' }).waitFor()
  await page.keyboard.press('Escape')
  await settingsTab('Оформление').click()
  await page.getByRole('combobox', { name: 'Язык интерфейса' }).click()
  await page.getByRole('option', { name: 'English' }).click()
  await page.locator('aside').getByRole('button', { name: 'Settings', exact: true }).waitFor()
  await page.getByRole('button', { name: 'Collapse to bar' }).click()
  await mini.getByText('Meeting', { exact: true }).waitFor({ timeout: 10000 })
  await mini.getByRole('button', { name: 'Expand app' }).click()
  await page.waitForFunction(() => !document.hidden)
  await assertNoKeyStore(app)
  await app.close()
  // Upgrade from the old version-specific marker without re-entering permissions setup.
  const installation = join(profile, 'installation.json')
  writeFileSync(
    installation,
    JSON.stringify({ id: '0.1.16-previous-binary', language: 'en', pendingAccess: false }),
  )
  app = await launch()
  await denyKeyStore(app)
  let again = await libraryWindow(app)
  await again.locator('.list-item').waitFor()
  await again.locator('aside').getByText('All recordings', { exact: true }).waitFor()
  const reopened = await again.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
  const changes = again.getByRole('dialog', { name: 'What’s new in Resona ' + reopened.appVersion })
  await changes.getByRole('region', { name: 'What’s new' }).waitFor()
  assert.ok((await changes.locator('li strong').count()) > 0)
  assert.doesNotMatch(await changes.innerText(), /\*\*|## English|## Русский|\]\(https:/)
  assert.equal(JSON.parse(readFileSync(installation, 'utf8')).appVersion, reopened.appVersion)
  await again.keyboard.press('Escape')
  await changes.waitFor({ state: 'detached' })
  // net.fetch alone misses a protocol registered after the first navigation.
  await again.locator('.list-item .play').first().click()
  await again
    .locator('audio')
    .first()
    .evaluate(async (audio) => {
      if (audio.error) throw Error(audio.error.message)
      if (audio.readyState >= 2) return
      await new Promise((resolve, reject) => {
        audio.addEventListener('loadeddata', resolve, { once: true })
        audio.addEventListener('error', () => reject(Error(audio.error?.message)), { once: true })
        setTimeout(() => reject(Error('Player did not load the saved recording')), 10000)
      })
    })
  const duration = await again
    .locator('audio')
    .first()
    .evaluate((a) => {
      a.pause()
      return a.duration
    })
  assert.ok(Math.abs(duration - item.duration / 1000) < 0.02, 'Incorrect saved audio duration')
  assert.equal(reopened.libraryProtection, 'plain')
  assertStorage(false)
  await assertNoKeyStore(app)
  assert.equal(reopened.entries[0].id, item.id)
  assert.equal(reopened.prefs.uiLanguage, 'en')
  assert.equal(reopened.prefs.language, 'auto')
  assert.match(reopened.prefs.summaryPrompt, /in English/)
  console.log('English UI in both windows and separate speech language survived restart')
  assert.equal(existsSync(master), false)
  await mockKeyStore(app, true)
  await again.locator('aside').getByRole('button', { name: 'Settings', exact: true }).click()
  await again.locator('.tabs').getByText('Data', { exact: true }).click()
  await again
    .locator('.library-protection')
    .getByRole('button', { name: 'Encrypt', exact: true })
    .click()
  const encryption = again.locator('.library-encryption')
  await encryption.waitFor()
  assert.equal(await encryption.locator('input').count(), 0)
  await encryption.getByRole('button', { name: 'Encrypt', exact: true }).click()
  await encryption.getByRole('button', { name: 'Copy password', exact: true }).click()
  await encryption.getByText('Copied', { exact: true }).waitFor()
  await encryption.getByRole('button', { name: 'Done', exact: true }).click()
  await again
    .locator('.library-protection')
    .getByRole('button', { name: 'Copy password', exact: true })
    .waitFor()
  assert.ok((await again.locator('.sync-state').getAttribute('aria-label')).includes('Encrypted'))
  assert.equal(await again.locator('.archive-protection input').count(), 0)
  await again.getByRole('button', { name: 'Existing archive', exact: true }).click()
  const archiveKey = again.getByLabel('Archive password', { exact: true })
  assert.equal(await archiveKey.inputValue(), '')
  assert.equal(await archiveKey.isEditable(), true)
  const protectedState = await again.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
  assert.equal(protectedState.libraryProtection, 'system')
  assert.equal(protectedState.entries.find((entry) => entry.id === item.id)?.duration, item.duration)
  assertStorage(true)
  const password = await app.evaluate(({ clipboard }) => clipboard.readText())
  // Boolean assertions avoid putting the recovery secret into assertion output.
  assert.ok(/^[A-Za-z0-9_-]{43}$/.test(password), 'Expected a generated 32-byte recovery key')
  const protectedMaster = readFileSync(master)
  await app.close()
  // --onboarding prevents a protected startup racing the test doubles and touching Keychain.
  // initialize then exercises automatic system unlock without entering a password.
  app = await launch(!testDPAPI)
  await mockKeyStore(app, true)
  again = await libraryWindow(app)
  if (!testDPAPI) await resumeGuardedLibrary(again)
  await again.locator('.list-item').waitFor()
  assert.equal(await again.locator('.library-unlock').count(), 0)
  assert.equal(
    (await again.evaluate(() => window.resona.invoke({ op: 'snapshot' }))).libraryProtection,
    'system',
  )
  if (testDPAPI) console.log('Windows DPAPI protected restart passed')
  else assert.ok((await app.evaluate(() => globalThis.__resonaSmokeKeyStoreCalls)).includes('decrypt'))
  await app.close()
  app = await launch(true)
  await denyKeyStore(app)
  again = await libraryWindow(app)
  await resumeGuardedLibrary(again)
  const locked = again.locator('.locked-library')
  await locked.waitFor()
  assert.equal(await again.evaluate(() => window.resona.invoke({ op: 'snapshot' })), undefined)
  assert.ok(readFileSync(master).equals(protectedMaster), 'Denied OS store must preserve master.key')
  assertStorage(true)
  await locked.locator('.recover-library').click()
  const unlock = again.locator('form.library-unlock')
  await unlock.locator('input[type=password]').waitFor()
  assert.equal(await unlock.locator('input[type=password]').count(), 1)
  await unlock.locator('input[type=password]').fill('Incorrect smoke password')
  await unlock.locator('button[type=submit]').click()
  await unlock.locator('[role=alert]').waitFor()
  assert.ok((await unlock.locator('[role=alert]').innerText()).trim())
  assert.equal(await again.evaluate(() => window.resona.invoke({ op: 'snapshot' })), undefined)
  assert.ok(readFileSync(master).equals(protectedMaster), 'Wrong recovery key must preserve master.key')
  assertStorage(true)
  // Avoid Playwright fill call logs containing the generated recovery secret on failure.
  await unlock.locator('input[type=password]').evaluate((input, value) => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    setter.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  }, password)
  await unlock.locator('button[type=submit]').click()
  await unlock.waitFor({ state: 'hidden' })
  await again.locator('.list-item').waitFor()
  const recovered = await again.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
  assert.equal(recovered.libraryProtection, 'recovered')
  assert.equal(recovered.entries.find((entry) => entry.id === item.id)?.duration, item.duration)
  const decrypted = await app.evaluate(async ({ net }, id) => {
    const response = await net.fetch('resona-audio://' + id + '/mix')
    return Array.from(new Uint8Array(await response.arrayBuffer()).slice(44))
  }, item.id)
  assert.ok(Buffer.from(decrypted).equals(expected), 'Recovered playback must match samples')
  await mockKeyStore(app, true)
  assert.equal(
    await again.evaluate(() => window.resona.invoke({ op: 'libraryEncryption', enabled: true })),
    true,
  )
  assert.equal(
    (await again.evaluate(() => window.resona.invoke({ op: 'snapshot' }))).libraryProtection,
    'system',
  )
  assert.equal(await again.evaluate(() => window.resona.invoke({ op: 'copyLibraryPassword' })), true)
  assert.ok(
    await app.evaluate(
      async ({ clipboard }, expected) => (await clipboard.readText()) === expected,
      password,
    ),
    'Rewrapping must retain the recovery key',
  )
  assertStorage(true)
  assert.equal(
    await again.evaluate(() => window.resona.invoke({ op: 'libraryEncryption', enabled: false })),
    true,
  )
  assert.equal(
    (await again.evaluate(() => window.resona.invoke({ op: 'snapshot' }))).libraryProtection,
    'plain',
  )
  assertStorage(false)
  await app.close()
  app = await launch()
  await denyKeyStore(app)
  again = await libraryWindow(app)
  await again.locator('.list-item').waitFor()
  assert.equal(await again.locator('.library-unlock').count(), 0)
  const unprotected = await again.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
  assert.equal(await again.locator('.release-notes').count(), 0, 'No repeat on ordinary restart')
  assert.equal(unprotected.libraryProtection, 'plain')
  assert.equal(unprotected.entries.find((entry) => entry.id === item.id)?.duration, item.duration)
  const plainAgain = await app.evaluate(async ({ net }, id) => {
    const response = await net.fetch('resona-audio://' + id + '/mix')
    return Array.from(new Uint8Array(await response.arrayBuffer()).slice(44))
  }, item.id)
  assert.ok(
    Buffer.from(plainAgain).equals(expected),
    'Plain playback after decryption must match samples',
  )
  assertStorage(false)
  await assertNoKeyStore(app)
  console.log(
    'Packaged plain/system migration, OS-store denial, recovery and return to plain passed on ' +
      process.platform,
  )
  if (hosted) {
    const invoke = (cmd) => again.evaluate((value) => window.resona.invoke(value), cmd)
    const meetingKeys = { start: 'Control+Alt+F5', pause: 'Control+Alt+F6', stop: 'Control+Alt+F7' }
    await invoke({ op: 'settings', prefs: { meetingKeys } })
    const registered = () =>
      app.evaluate(
        ({ globalShortcut }, keys) => keys.map((key) => globalShortcut.isRegistered(key)),
        Object.values(meetingKeys),
      )
    assert.deepEqual(await registered(), [true, true, true])
    await invoke({ op: 'captureKeys', active: true })
    assert.deepEqual(await registered(), [false, false, false])
    await invoke({ op: 'captureKeys', active: false })
    assert.deepEqual(await registered(), [true, true, true])
    console.log('Global meeting shortcuts registered, suspended during editing and restored')
    if (windows) {
      // Only capture the packaged test app on an isolated hosted runner.
      // The launcher PID may belong to a shell. EnumWindows returns the
      // native owner of the visible window, after its first frame is shown.
      const owner = await app.evaluate(({ BrowserWindow }) => {
        const [library] = BrowserWindow.getAllWindows()
        library.show()
        return process.pid
      })
      let source
      for (let attempt = 0; attempt < 20 && !source; attempt++) {
        source = (await invoke({ op: 'apps' })).find((x) => x.pid === owner)
        if (!source) await delay(150)
      }
      assert.ok(source, 'Missing visible Resona window for PID ' + owner)
      console.log('Selected app from native window list:', source)
      await invoke({ op: 'start', kind: 'meeting', pid: source.pid, source: source.name, mic: false })
      try {
        await again
          .locator('.recorder.live button[aria-label="Pause"]:enabled')
          .waitFor({ timeout: 10000 })
        await delay(800)
        await again.getByRole('button', { name: 'Pause', exact: true }).click()
        await again.getByRole('button', { name: 'Resume', exact: true }).click()
        await delay(600)
      } finally {
        await invoke({ op: 'stop' })
      }
      await again.locator('.recorder .record').waitFor({ timeout: 10000 })
      const captured = (await invoke({ op: 'snapshot' })).entries.find((e) => e.source === source.name)
      assert.ok(
        captured?.duration > 500 &&
          captured.tracks.length &&
          captured.tracks.every((t) => t.channel === 'system'),
      )
      console.log('Windows selected-process WASAPI stream, pause and resume:', captured.duration, 'ms')
    }
  }
  if (process.env.RESONA_TEST_SPEECH === 'true') {
    const invoke = (cmd) => again.evaluate((value) => window.resona.invoke(value), cmd)
    // waitForFunction treats a pending IPC promise as truthy. Check the resolved snapshot.
    async function until(predicate, timeout = 15000) {
      const deadline = Date.now() + timeout
      do {
        const state = await invoke({ op: 'snapshot' })
        if (predicate(state)) return state
        await delay(200)
      } while (Date.now() < deadline)
      throw Error('Timed out waiting for ' + predicate)
    }
    if (windows && hosted) {
      await invoke({ op: 'settings', prefs: { listen: true } })
      try {
        await until((s) => s.permissions.hook)
        await invoke({ op: 'check' })
        const { verified, signal } = await invoke({ op: 'snapshot' })
        console.log('Windows dictation hook ready. Runner audio buffers:', verified, 'Signal:', signal)
        assert.ok(!signal.mic || verified.mic)
        assert.ok(!signal.system || verified.system)
        if (verified.system) {
          // Only ever use the disposable Windows runner's output, never a developer's desktop.
          await invoke({ op: 'start', kind: 'meeting', pid: 0, mic: false, source: 'Test' })
          let output
          try {
            await until((s) => s.active && !s.active.starting)
            output = await again.evaluate(async (id) => {
              const devices = await navigator.mediaDevices.enumerateDevices()
              const audio = new Audio('resona-audio://' + id + '/mix')
              let failure = ''
              void audio.play().catch((err) => {
                failure = err.message
              })
              await new Promise((resolve) => setTimeout(resolve, 1800))
              audio.pause()
              return {
                outputs: devices.filter((d) => d.kind === 'audiooutput').length,
                position: audio.currentTime,
                failure,
              }
            }, item.id)
            console.log('Runner playback device check:', output)
          } finally {
            await invoke({ op: 'stop' })
          }
          const recorded = (await until((s) => !s.active)).entries.find((e) => e.source === 'Test')
          assert.ok(recorded?.tracks.length && recorded.tracks.every((t) => t.channel === 'system'))
          const tone = await app.evaluate(async ({ net }, id) => {
            const response = await net.fetch('resona-audio://' + id + '/system')
            const pcm = new Int16Array(await response.arrayBuffer(), 44)
            // A silent WASAPI stream can still contain +/-1 PCM dither. Measure
            // the 440 Hz reference tone in a half-second window during playback.
            let peak = 0,
              real = 0,
              imaginary = 0
            for (let i = 8000; i < 16000 && i < pcm.length; i++) {
              peak = Math.max(peak, Math.abs(pcm[i]))
              const phase = (2 * Math.PI * 440 * i) / 16000
              real += pcm[i] * Math.cos(phase)
              imaginary += pcm[i] * Math.sin(phase)
            }
            return { samples: pcm.length, peak, amplitude440: Math.hypot(real, imaginary) / 4000 }
          }, recorded.id)
          console.log('WASAPI recording from runner playback:', tone)
          assert.ok(tone.samples > 16000)
          if (output.outputs) {
            assert.equal(output.failure, '')
            assert.ok(output.position > 1, 'Player did not advance')
            assert.ok(tone.amplitude440 > 32, 'No 440 Hz signal in system audio')
          } else console.warn('No Windows output device. Audible loopback was not tested.')
        }
      } finally {
        await invoke({ op: 'settings', prefs: { listen: false } })
      }
    }

    for (const id of ['silero', 'gigaam4', 'parakeet', 'sortformer', 'whisper']) {
      console.log('Loading', id)
      await invoke({ op: 'install', id })
      if (id === 'whisper') continue // Exercise it through import, VAD and the transcription queue below.
      const prefs = { language: id === 'parakeet' ? 'en' : 'ru' }
      const result = await invoke({ op: 'probe', target: id, prefs, keys: {} })
      assert.ok(result.ok, result.message)
      console.log(id, result.message)
    }

    await invoke({ op: 'settings', prefs: { meeting: 'whisper', autoTranscribe: true } })
    const sample = JSON.parse(readFileSync('assets/voice-test.json', 'utf8'))
    const audio = (language) => gunzipSync(Buffer.from(sample[language], 'base64'))
    if (hosted) {
      // Feed the real recorder's pipe at the capture boundary. The runner needs
      // no microphone or permission dialogs to exercise the overlay and ASR.
      await app.evaluate(({ systemPreferences }, fixture) => {
        const cp = process.getBuiltinModule('node:child_process')
        const { PassThrough } = process.getBuiltinModule('node:stream')
        const { EventEmitter } = process.getBuiltinModule('node:events')
        const spawn = cp.spawn
        systemPreferences.getMediaAccessStatus = () => 'granted'
        cp.spawn = (name, args, ...rest) => {
          if (args[0] !== 'record' || args[1] !== 'mic') return spawn(name, args, ...rest)
          cp.spawn = spawn
          const child = Object.assign(new EventEmitter(), {
            stdin: new PassThrough(),
            stdout: new PassThrough(),
            stderr: new PassThrough(),
            exitCode: null,
            signalCode: null,
          })
          const send = (event) => child.stdout.write(JSON.stringify(event) + '\n')
          send({ type: 'ready' })
          const pcm = process.getBuiltinModule('node:zlib').gunzipSync(Buffer.from(fixture, 'base64'))
          // A microphone streams actual silence. Timestamp gaps would instead
          // flush ten discontinuous tracks in a single tick and trip backpressure.
          const phrase = Buffer.concat([pcm, Buffer.alloc(900 * 32)])
          const data = phrase.toString('base64')
          for (let n = 0; n < 10; n++)
            send({ type: 'audio', channel: 'mic', at: (n * phrase.length) / 32, data })
          child.stdin.on('finish', () => {
            child.stdout.end()
            child.stderr.end()
            setTimeout(() => {
              child.exitCode = 0
              child.emit('close', 0)
            }, 20)
          })
          return child
        }
      }, sample.ru)
      await invoke({ op: 'settings', prefs: { dictation: 'parakeet', language: 'ru', silence: true } })
      const nextWindow = app.waitForEvent('window', { timeout: 15000 })
      await invoke({ op: 'dictate' })
      const overlay = await nextWindow
      await overlay.locator('#pill[data-phase=recording]').waitFor({ timeout: 15000 })
      await overlay.locator('#pause').click()
      await overlay.locator('#pill[data-phase=paused]').waitFor()
      await overlay.locator('#pause').click()
      await overlay.locator('#stop').click()
      const done = await until((s) => !s.active && !s.queue.length, 180000)
      const dictation = done.entries.find((e) => e.kind === 'dictation')
      assert.equal(dictation?.status, 'ready', dictation?.message)
      assert.ok(
        dictation.duration > 39000 && dictation.tracks.length > 1 && dictation.segments.length > 1,
      )
      console.log('Dictation overlay and multi-part transcription passed', dictation.duration)
      await invoke({ op: 'settings', prefs: { language: 'auto' } })
    }
    const source = join(profile, 'speech.wav')
    execFileSync(
      ffmpeg,
      ['-v', 'error', '-f', 's16le', '-ar', '16000', '-ac', '1', '-i', 'pipe:0', source],
      {
        input: Buffer.concat([audio('ru'), Buffer.alloc(64000), audio('en')]),
      },
    )
    await app.evaluate(({ dialog }, file) => {
      dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [file] })
    }, source)
    await invoke({ op: 'import' })
    const finished = await until((s) => !s.queue.length, 240000)
    const meeting = finished.entries.find((e) => e.title === 'speech')
    assert.equal(meeting?.status, 'ready', meeting?.message)
    console.log('Whisper Large v3 after silence detection:', meeting.segments)
    const russian = meeting.segments.find((s) => /здравств|добр|утр/i.test(s.text))
    const english = meeting.segments.find((s) => /speech|recognition|test/i.test(s.text))
    assert.ok(
      russian && english && english.start - russian.end >= 1000,
      'Expected two phrases with a pause',
    )
    assert.ok(
      meeting.segments.every(
        (s) => s.channel === 'system' && s.start >= 0 && s.end <= meeting.duration + 1,
      ),
    )
  }
} finally {
  await app?.close()
  rmSync(profile, { recursive: true, force: true, maxRetries: 4, retryDelay: 300 })
}
