// Runs the actual Jobs/FLAC/worker path with the bundled synthetic phrase, never user recordings.
import { build } from 'esbuild'
import { mkdirSync, mkdtempSync, rmSync, readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { homedir, cpus } from 'node:os'
import { join, resolve } from 'node:path'
import { gunzipSync } from 'node:zlib'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'

const root = process.env.APPDATA || join(homedir(), 'Library', 'Application Support')
const dir = resolve(process.env.RESONA_MODELS || join(root, 'Resona', 'models'))
const count = Number(process.argv.slice(2).find((arg) => !arg.startsWith('--')) || 20)
if (!Number.isInteger(count) || count < 2 || count > 1000) throw Error('Expected 2–1000 iterations')
const meeting = process.argv.includes('--meeting')
const minutes = Number(process.argv.find((arg) => arg.startsWith('--minutes='))?.split('=')[1] ?? 2)
if (!Number.isInteger(minutes) || minutes < 1 || minutes > 60) throw Error('Expected 1–60 minutes')

const compare = meeting || process.argv.includes('--compare')
const cpu = process.argv.includes('--cpu')
const auto = process.argv.includes('--auto')
if (cpu && auto) throw Error('Choose --cpu or --auto')
if (auto || cpu) process.env.RESONA_GIGAAM_BACKEND = cpu ? 'cpu' : 'auto'
const mode = cpu ? 'cpu' : auto ? 'auto' : 'app'
const expectedBackend = process.argv.find((arg) => arg.startsWith('--require-backend='))?.split('=')[1]
if (expectedBackend && !['cpu', 'vulkan', 'cuda', 'metal'].includes(expectedBackend))
  throw Error('Expected --require-backend=cpu|vulkan|cuda|metal')
if (expectedBackend && !compare) throw Error('--require-backend requires --meeting or --compare')
mkdirSync('.artifacts', { recursive: true })
const bin = mkdtempSync(resolve('.artifacts', 'dictation-bench-'))
try {
  const options = {
    bundle: true,
    platform: 'node',
    format: 'cjs',
    external: ['electron', 'koffi', 'transcribe-cpp'],
    define: { __RESONA_TEST_TOOLS__: 'true' },
    target: 'node22',
  }
  await build({
    ...options,
    entryPoints: ['speech/worker.ts'],
    outfile: join(bin, 'speech-worker.cjs'),
  })
  await build({
    ...options,
    stdin: {
      contents: `
    export { Jobs } from './desktop/processing'
    export { Vault } from './desktop/vault'
    export { entry } from './desktop/domain'
    export { encode } from './desktop/audio'
    export { closeSpeech, listModels, warmDictation } from './speech'
    export { SpeechProcess } from './speech/runtime'
    export { configureModelFallback } from './speech/models'
  `,
      resolveDir: process.cwd(),
    },
    outfile: join(bin, 'benchmark.cjs'),
  })
  const {
    Jobs,
    Vault,
    entry,
    encode,
    closeSpeech,
    listModels,
    warmDictation,
    SpeechProcess,
    configureModelFallback,
  } = createRequire(import.meta.url)(join(bin, 'benchmark.cjs'))
  try {
    if (process.env.RESONA_MODELS_FALLBACK)
      configureModelFallback(dir, resolve(process.env.RESONA_MODELS_FALLBACK))
    const installed = (await listModels(dir)).filter((m) => m.installed).map((m) => m.id)
    if (
      !installed.includes('gigaam4') ||
      !installed.includes('silero') ||
      (compare && !meeting && !installed.includes('whisper'))
    )
      throw Error(
        'Install GigaAM v4 + Silero (and Whisper Large v3 for --compare), or set RESONA_MODELS.',
      )
    const pcm = gunzipSync(
      Buffer.from(JSON.parse(readFileSync('assets/voice-test.json', 'utf8')).ru, 'base64'),
    )
    const vault = await Vault.open(join(bin, 'library'), {})
    vault.settings({
      ...vault.prefs,
      dictation: 'gigaam4',
      language: 'ru',
      silence: true,
      separate: !process.argv.includes('--no-speakers'),
      dictationCleanup: false,
    })
    // Alternating voices on two channels cross the 84 s meeting window.
    // Use real encoded fixtures and stable start times, never personal audio.
    const tracks = Array.from({ length: meeting ? minutes * 15 : 1 }, (_, i) => {
      const channel = i % 2 ? 'system' : 'mic'
      return {
        name: channel + '-' + String(i).padStart(6, '0') + '.flac',
        channel,
        start: i * 4000,
        samples: pcm.length / 2,
      }
    })
    const item = vault.put({
      ...entry(compare ? 'meeting' : 'dictation', 'Test', ''),
      duration: meeting ? minutes * 60000 : pcm.length / 32,
      tracks,
      status: 'pending',
    })
    const flac = await encode(pcm)
    for (const track of tracks) vault.audio(item.id, track.name, flac)
    const jobs = new Jobs(
      vault,
      dir,
      () => {},
      console.error,
      () => {},
    )
    const run = SpeechProcess.prototype.run
    const processes = new WeakSet()
    let workers = 0,
      recognizer,
      stages
    SpeechProcess.prototype.run = async function (request, signal, onDevice) {
      if (!processes.has(this)) {
        processes.add(this)
        workers++
      }
      if (request.op === 'recognize' || request.op === 'warm') {
        recognizer = this
        if (cpu) request.backend = 'cpu'
      }
      const start = performance.now()
      try {
        return await run.call(this, request, signal, (device) => {
          if (device.measured) {
            stages.encode += device.measured.encodeMs
            stages.decode += device.measured.decodeMs
          }
          onDevice?.(device)
        })
      } finally {
        const stage =
          request.op === 'recognize'
            ? 'asr'
            : request.op === 'separate'
              ? 'separation'
              : request.op === 'open'
                ? 'open'
                : 'vad'
        stages[stage] += performance.now() - start
      }
    }
    if (compare) {
      const round = (n) => Math.round(n * 10) / 10
      for (const model of meeting ? ['gigaam4'] : ['gigaam4', 'whisper']) {
        if (recognizer) await recognizer.close()
        const rows = []
        let stats
        for (let i = 0; i <= count; i++) {
          stages = { open: 0, vad: 0, asr: 0, separation: 0, encode: 0, decode: 0 }
          const start = performance.now()
          const ok = await jobs.enqueue(item.id, undefined, undefined, undefined, model)
          const total = performance.now() - start
          const result = vault.get(item.id)
          assert(ok && result.segments.length, `Synthetic recording not recognized: ${result.message}`)
          if (meeting) {
            for (const track of tracks)
              assert(
                result.segments.some(
                  (segment) =>
                    segment.channel === track.channel &&
                    segment.start >= track.start - 250 &&
                    segment.start < track.start + 4000,
                ),
                'Missed a phrase on ' + track.channel + ' at ' + track.start,
              )
            for (const channel of ['mic', 'system']) {
              const segments = result.segments.filter((s) => s.channel === channel)
              assert(
                segments.some((s) => /добр|утр|здравств/i.test(s.text)),
                'Unexpected transcript on ' + channel,
              )
            }
          }
          stats = await run.call(recognizer, { op: 'stats' })
          const words = ['mic', 'system'].map((channel) =>
            result.segments
              .filter((segment) => segment.channel === channel)
              .sort((a, b) => a.start - b.start)
              .flatMap((segment) => segment.text.toLowerCase().match(/\p{L}+/gu) ?? []),
          )
          if (expectedBackend)
            assert(
              stats.backend?.toLowerCase().startsWith(expectedBackend),
              `Expected ${expectedBackend}, actually used ${stats.backend}`,
            )
          rows.push({
            ...(meeting
              ? {
                  segments: result.segments.length,
                  workerMiB: round(stats.rss / 1048576),
                  parallel: jobs.lastMeetingPerformance?.parallel,
                  separationBackend: jobs.lastMeetingPerformance?.separationBackend,
                  mainMiB: round(process.memoryUsage.rss() / 1048576),
                  separation: round(stages.separation),
                  realTimeSpeed: round(item.duration / total),
                  transcriptHash: createHash('sha256')
                    .update(JSON.stringify(result.segments))
                    .digest('hex'),
                  words: words.flat().length,
                  textHash: createHash('sha256').update(JSON.stringify(words)).digest('hex'),
                  ...(process.argv.includes('--transcript') && { transcript: result.segments }),
                  encode: round(stages.encode),
                  decode: round(stages.decode),
                }
              : {}),

            iteration: i,
            open: round(stages.open),
            vad: round(stages.vad),
            asr: round(stages.asr),
            // Overlapping preparation and ASR can sum to more than wall time.
            stageSum: round(stages.open + stages.vad + stages.asr + stages.separation),
            total: round(total),
          })
        }
        if (meeting && process.argv.includes('--check-release')) {
          await new Promise((resolve) => setTimeout(resolve, 17_000))
          assert(!recognizer.alive, 'Meeting worker still running after idle timeout')
          console.error('Meeting worker released after timeout')
        }
        console.log(
          JSON.stringify(
            {
              model,
              os: process.platform,
              arch: process.arch,
              cpu: cpus()[0]?.model,
              backend: stats.backend,
              device: stats.device,
              mode,
              sampleMs: item.duration,
              iterations: count,
              timingsMs: { first: rows[0], repeats: rows.slice(1) },
            },
            null,
            2,
          ),
        )
      }
    } else {
      const rows = []
      const memory = []
      let backend, device
      const warm = performance.now()
      stages = { vad: 0, asr: 0, separation: 0 }
      await warmDictation(dir, 'gigaam4')
      const warmMs = performance.now() - warm
      for (let i = 0; i <= count; i++) {
        stages = { vad: 0, asr: 0, separation: 0 }
        const start = performance.now()
        let text
        const ok = await jobs.enqueue(item.id, (value) => {
          text = value
          stages.toInsert = performance.now() - start
        })
        assert(ok && text && /утр|здравств|добр/i.test(text), 'Synthetic phrase not recognized')
        rows.push(stages)
        if (i === 0 || i === count || i % Math.max(1, Math.floor(count / 4)) === 0) {
          global.gc?.()
          const stats = await run.call(recognizer, { op: 'stats' })
          backend = stats.backend
          device = stats.device
          const { rss, heapUsed, external } = process.memoryUsage()
          const mib = (bytes) => Math.round((bytes / 1048576) * 10) / 10
          memory.push({
            iteration: i,
            workerMiB: mib(stats.rss),
            mainMiB: mib(rss),
            mainHeapMiB: mib(heapUsed),
            mainExternalMiB: mib(external),
          })
        }
      }
      const round = (n) => Math.round(n * 10) / 10
      const first = rows.shift()
      const timings = Object.fromEntries(
        Object.keys(first).map((key) => {
          const sorted = rows.map((row) => row[key]).sort((a, b) => a - b)
          const percentile = (p) => round(sorted[Math.ceil(sorted.length * p) - 1])
          return [key, { first: round(first[key]), p50: percentile(0.5), p95: percentile(0.95) }]
        }),
      )
      let idleReleased
      if (process.argv.includes('--idle')) {
        await new Promise((resolve) => setTimeout(resolve, 63500))
        idleReleased = !recognizer.alive
        assert(idleReleased, 'Dictation worker still running after idle timeout')
        await recognizer.close()
      }
      console.log(
        JSON.stringify(
          {
            os: process.platform,
            arch: process.arch,
            cpu: cpus()[0]?.model,
            backend,
            device,
            mode,
            sampleMs: pcm.length / 32,
            gcAtCheckpoints: !!global.gc,
            iterations: count,
            workers,
            warmMs: round(warmMs),
            timingsMs: timings,
            memory,
            idleReleased,
          },
          null,
          2,
        ),
      )
    }
  } finally {
    await closeSpeech()
  }
} finally {
  rmSync(bin, { recursive: true, force: true })
}
