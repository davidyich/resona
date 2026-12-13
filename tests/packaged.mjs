import { _electron as electron } from 'playwright'
import { strict as assert } from 'node:assert'
import { execFileSync } from 'node:child_process'
import { tmpdir } from 'node:os'
import { existsSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync } from 'node:fs'
import { gunzipSync } from 'node:zlib'
import { setTimeout as delay } from 'node:timers/promises'
import { resolve, join } from 'node:path'

// The default smoke test needs neither a microphone nor downloaded ASR weights.
const windows = process.platform === 'win32'
const hosted =
  process.env.GITHUB_ACTIONS === 'true' && process.env.RUNNER_ENVIRONMENT === 'github-hosted'
const executablePath = resolve(
  windows ? 'release/win-unpacked/Resona.exe' : 'release/mac-arm64/Resona.app/Contents/MacOS/Resona',
)
const profile = mkdtempSync(join(tmpdir(), 'resona-smoke-'))
const launch = () =>
  electron.launch({
    executablePath,
    args: ['--lang=en-US', '--user-data-dir=' + profile],
    timeout: 45000,
  })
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
  const page = await app.firstWindow()
  page.setDefaultTimeout(15000)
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
  assert.equal(existsSync(master), false, 'Audio setup must precede the first Keychain request')
  assert.equal(await page.evaluate(() => window.resona.invoke({ op: 'snapshot' })), undefined)
  // Deny only the first attempt. The retry must go through the actual system key store.
  await app.evaluate(({ safeStorage }) => {
    const available = safeStorage.isAsyncEncryptionAvailable
    safeStorage.isAsyncEncryptionAvailable = async () => {
      safeStorage.isAsyncEncryptionAvailable = available
      return false
    }
  })
  await page.getByRole('button', { name: 'Продолжить', exact: true }).click()
  await page.getByRole('heading', { name: 'Библиотека закрыта' }).waitFor()
  assert.equal(existsSync(master), false)
  assert.equal(await page.evaluate(() => window.resona.invoke({ op: 'snapshot' })), undefined)
  await page.getByRole('button', { name: 'Открыть библиотеку', exact: true }).click()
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
  assert.equal(before.prefs.glass, false)
  assert.equal(before.prefs.accent, 'blue')
  assert.equal(before.prefs.autoSync, false)
  assert.equal(before.prefs.repo, '')
  assert.equal(
    await page.getByRole('switch', { name: 'Whisper Large v3' }).getAttribute('aria-checked'),
    'false',
  )
  assert.equal(existsSync(join(profile, 'models')), false)
  await page.getByRole('button', { name: 'Пропустить', exact: true }).click()
  await page.locator('aside').waitFor()
  assert.equal(existsSync(join(profile, 'models')), false)
  console.log('No bundled weights or first-run downloads without confirmation')
  assert.ok(existsSync(master))
  await page.evaluate(() => window.resona.invoke({ op: 'settings', prefs: { listen: false } }))
  await app.evaluate(({ dialog }, source) => {
    dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [source] })
  }, path)
  await page.getByRole('button', { name: 'Импорт', exact: true }).click()
  await page.getByText('Ожидает расшифровки', { exact: true }).waitFor()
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
  assert.ok(Buffer.from(playback).equals(expected), 'Decrypted playback must match decoded samples')
  // Use real pointer clicks to exercise the popover above the recording dock.
  const sourceTrigger = page.getByRole('button', { name: 'Настроить звук встречи' })
  await sourceTrigger.click()
  const audio = page.getByRole('dialog', { name: 'Источники звука' })
  const entire = audio.getByRole('button', { name: 'Весь компьютер' })
  const fullMic = audio.getByRole('switch', { name: 'Микрофон' })
  await entire.click()
  assert.equal(await entire.getAttribute('aria-pressed'), 'true')
  await fullMic.click()
  await page.keyboard.press('Escape')
  await audio.waitFor({ state: 'hidden' })
  assert.equal(await sourceTrigger.evaluate((button) => document.activeElement === button), true)
  await sourceTrigger.click()
  assert.equal(await fullMic.getAttribute('aria-checked'), 'true')
  await fullMic.click()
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
  await mini.getByRole('button', { name: 'Настроить звук встречи' }).click()
  const microphone = mini.getByRole('switch', { name: 'Микрофон' })
  await microphone.waitFor()
  assert.equal(await microphone.getAttribute('aria-checked'), 'false')
  await microphone.click()
  await mini.getByRole('button', { name: 'Готово' }).click()
  await mini.getByRole('button', { name: 'Заметка' }).click()
  await mini.getByRole('button', { name: 'Развернуть приложение' }).click()
  await page.waitForFunction(() => !document.hidden)
  assert.deepEqual(await visible(), ['#library'])
  await page.locator('.rd-player').waitFor()
  await page.getByRole('button', { name: 'Записать заметку' }).waitFor()
  await page.locator('aside').getByRole('button', { name: 'Настройки', exact: true }).click()
  const settingsTab = (name) => page.locator('.tabs').getByText(name, { exact: true })
  await page.locator('.dictation-bindings').waitFor()
  assert.equal(await page.locator('.dictation-bindings .key-entry').count(), 2)
  await settingsTab('Синхронизация').click()
  const syncFields = page.locator('.sync-settings')
  await syncFields.waitFor()
  const layout = await syncFields.evaluate((el) => {
    const nodes = el.querySelectorAll('input,button.icon,button.toggle,.sync-submit-buttons button')
    return {
      heights: [...nodes].map((e) => e.getBoundingClientRect().height),
      overflow: el.scrollWidth - el.clientWidth,
    }
  })
  assert.ok(layout.heights.length >= 7 && layout.heights.every((h) => h === 34), JSON.stringify(layout))
  assert.ok(layout.overflow <= 1)
  await settingsTab('Оформление').click()
  await page.getByRole('combobox', { name: 'Язык интерфейса' }).click()
  await page.getByRole('option', { name: 'English' }).click()
  await page.locator('aside').getByRole('button', { name: 'Settings', exact: true }).waitFor()
  await page.getByRole('button', { name: 'Collapse to bar' }).click()
  await mini.getByText('Meeting', { exact: true }).waitFor({ timeout: 10000 })
  await mini.getByRole('button', { name: 'Expand app' }).click()
  await page.waitForFunction(() => !document.hidden)
  await app.close()
  app = await launch()
  const again = await app.firstWindow()
  await again.locator('.list-item').waitFor()
  await again.locator('aside').getByText('All recordings', { exact: true }).waitFor()
  const reopened = await again.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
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
  assert.equal(reopened.entries[0].id, item.id)
  assert.equal(reopened.prefs.uiLanguage, 'en')
  assert.equal(reopened.prefs.language, 'auto')
  assert.match(reopened.prefs.summaryPrompt, /in English/)
  console.log('English UI in both windows and separate speech language survived restart')
  console.log(
    'Packaged import, calendar, floating window and encrypted archive passed on ' + process.platform,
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

    await invoke({ op: 'settings', prefs: { autoTranscribe: true } })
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
