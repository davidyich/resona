import { join } from 'node:path'
import { cudaDir, verifyCuda } from './cuda-pack'
import { accelerator, type BackendPolicy, type SpeechDevice } from './backend'
import { gigaamWindow } from './gigaam-window'
import { Activity } from './activity'
import { configureModelFallback } from './models'
import type { Request, LocalRequest } from './runtime'
import { SessionPool, type Decoder } from './session-pool'
import type { TranscribeModel, TranscriptionResult } from 'transcribe-cpp'
import { normalizeSegment } from './openai.js'
import { SAMPLE_RATE, type Segment } from './types.js'

let loaded:
  | {
      path: string
      backend: BackendPolicy
      device: SpeechDevice
      model: TranscribeModel
      pool: SessionPool
    }
  | undefined

// Keep CUDA DLLs private to this process. No system-wide PATH or driver changes.
const cudaLibraries: unknown[] = []
async function loadCuda(root?: string) {
  if (process.platform !== 'win32' || !root || !(await verifyCuda(root)))
    throw Error('CUDA pack unavailable')
  const dir = cudaDir(root)
  const { default: koffi } = await import('koffi')
  for (const name of [
    'cudart64_12.dll',
    'cublasLt64_12.dll',
    'cublas64_12.dll',
    'ggml-base.dll',
    'ggml.dll',
  ]) {
    cudaLibraries.push(koffi.load(join(dir, name)))
  }
  process.env.TRANSCRIBE_LIBRARY = join(dir, 'transcribe.dll')
}
async function sessionFor(path: string, backend: BackendPolicy = 'auto', cudaRoot?: string) {
  if (loaded?.path === path && loaded.backend === backend) return loaded
  if (loaded) {
    loaded.pool.dispose()
    loaded = undefined
  }
  // Import the binding before any DLL is loaded: its FFI module configures
  // Koffi's worker stack. Loading CUDA first freezes that configuration and
  // makes the binding throw, silently sending every meeting back to Vulkan.
  // Importing is GPU-free; the native provider is selected on the first API call.
  const { TranscribeModel, getAvailableBackendsAsync } = await import('transcribe-cpp')
  if (backend === 'cuda') await loadCuda(cudaRoot)
  const selected =
    backend === 'vulkan' || backend === 'cuda'
      ? accelerator(await getAvailableBackendsAsync(), backend)
      : undefined
  if (backend === 'cuda' && !selected) throw Error('CUDA driver is unavailable')
  let model: TranscribeModel
  try {
    model = await TranscribeModel.load(
      path,
      selected ? { device: selected } : { backend: backend === 'auto' ? 'auto' : 'cpu' },
    )
  } catch (error) {
    if (backend !== 'auto') throw error
    model = await TranscribeModel.load(path, { backend: 'cpu' })
  }
  try {
    const device = model.device
    if (backend === 'cuda' && device.kind.toLowerCase() !== 'cuda')
      throw Error('CUDA device unavailable')
    loaded = {
      path,
      backend,
      device: {
        backend: device.kind,
        ...(backend === 'vulkan' && !selected && { fallback: 'unavailable' as const }),
        device: device.description || device.name,
        gpu: device.deviceType === 'gpu' || device.deviceType === 'igpu',
      },
      model,
      pool: new SessionPool(path, model, selected),
    }
    return loaded
  } catch (error) {
    model.dispose()
    throw error
  }
}

// Prefer a quiet 40 ms frame in the two seconds before the model's limit.
function windowEnd(samples: Float32Array, start: number, limit: number): number {
  const end = Math.min(start + limit, samples.length)
  const frame = SAMPLE_RATE / 25
  if (end === samples.length || limit < SAMPLE_RATE * 4) return end
  const searchStart = end - 2 * SAMPLE_RATE
  let bestEnd = end
  let bestEnergy = Number.POSITIVE_INFINITY
  for (let position = end - frame; position >= searchStart; position -= frame) {
    let energy = 0
    for (let index = position; index < position + frame; index++) energy += samples[index] ** 2
    if (energy < bestEnergy) {
      bestEnergy = energy
      bestEnd = position + frame / 2
    }
  }
  return bestEnd
}

function appendResult(
  segments: Segment[],
  result: TranscriptionResult,
  startSample: number,
  endSample: number,
  timeWords: boolean,
) {
  const offset = Math.round((startSample * 1000) / SAMPLE_RATE)
  const end = Math.round((endSample * 1000) / SAMPLE_RATE)
  const initialLength = segments.length
  for (const segment of result.segments) {
    if (segment.t0Ms < 0 || segment.t1Ms <= segment.t0Ms) continue
    const value = normalizeSegment(
      offset + Math.max(0, segment.t0Ms),
      offset + segment.t1Ms,
      segment.text,
      end,
    )
    if (value) segments.push(value)
  }
  if (segments.length === initialLength && result.text.trim()) {
    // GigaAM can return token times without a native segment.
    let first = Infinity
    let last = -Infinity
    // GigaAM v4 exposes SentencePiece tokens even when words[] is empty.
    const wordStarts: number[] = []
    for (const token of result.tokens) {
      if (
        !Number.isFinite(token.t0Ms) ||
        !Number.isFinite(token.t1Ms) ||
        token.t0Ms < 0 ||
        token.t1Ms <= token.t0Ms
      )
        continue
      first = Math.min(first, token.t0Ms)
      last = Math.max(last, token.t1Ms)
      if (timeWords && (wordStarts.length === 0 || token.text.startsWith('▁')))
        wordStarts.push(offset + token.t0Ms)
    }
    const timed = normalizeSegment(offset + first, offset + last, result.text, end)
    if (timed && wordStarts.length > 1 && wordStarts.at(-1)! < timed.end) timed.wordStarts = wordStarts
    segments.push(timed ?? { start: offset, end, text: result.text.trim() })
  }
}

const controller = new AbortController()
async function recognize(request: LocalRequest) {
  const { path, backend, cudaRoot, pcm, following, meeting, model: id } = request
  const { pool, device } = await sessionFor(path, backend, cudaRoot)
  const report = meeting && id === 'gigaam4'
  if (report && process.connected) process.send?.({ device })
  const measured = { encodeMs: 0, decodeMs: 0, rss: 0, parallel: 0 }
  const results = await pool.run(following ? [pcm, ...following] : [pcm], (decoder, input) =>
    decodeWindow(decoder, input, request, measured),
  )
  if (
    report &&
    process.connected &&
    (typeof __RESONA_TEST_TOOLS__ === 'undefined' || __RESONA_TEST_TOOLS__)
  ) {
    measured.rss = process.memoryUsage.rss()
    measured.parallel = Math.min(pool.size, 1 + (following?.length ?? 0))
    process.send?.({ device: { ...device, measured } })
  }
  return following ? results : results[0]
}

async function decodeWindow(
  { model, session }: Decoder,
  pcm: Uint8Array,
  { language, meeting, model: id }: LocalRequest,
  measured: NonNullable<SpeechDevice['measured']>,
): Promise<Segment[]> {
  const samples = new Float32Array(pcm.byteLength / 2)
  const view = new DataView(pcm.buffer, pcm.byteOffset, pcm.byteLength)
  let hasAudio = false
  for (let index = 0; index < samples.length; index++) {
    samples[index] = view.getInt16(index * 2, true) / 32768
    hasAudio ||= samples[index] !== 0
  }
  if (!hasAudio) return []

  const nativeMaxMs = session.limits.effectiveMaxAudioMs || model.capabilities.maxAudioMs
  const maxMs = Math.min(28_000, nativeMaxMs > 0 ? nativeMaxMs : Infinity)
  const limit = Math.max(1, Math.floor((maxMs * SAMPLE_RATE) / 1000))
  const options = {
    language: id === 'gigaam' ? undefined : language === 'auto' ? undefined : language,
    timestamps: 'segment',
    signal: controller.signal,
  } as const

  const segments: Segment[] = []
  // The native decoder may reject one dense or repetitive passage. Retry only
  // that passage in smaller windows, never publish its partial transcript.
  const { OutputTruncated } = await import('transcribe-cpp')
  async function decode(start: number, end: number, depth = 0): Promise<void> {
    controller.signal.throwIfAborted()
    if (meeting && id === 'gigaam4') {
      const trimmed = gigaamWindow(samples, start, end)
      if (!trimmed) return
      start = trimmed.start
      end = trimmed.end
    } else if (!samples.subarray(start, end).some((sample) => sample !== 0)) return
    const window = samples.subarray(start, end)
    try {
      const result = await session.run(window, options)
      measured.encodeMs += result.timings.encodeMs
      measured.decodeMs += result.timings.decodeMs
      if (result.aborted) throw new Error('Local transcription did not complete')
      if (!result.truncated) {
        appendResult(
          segments,
          result,
          start,
          end,
          process.platform === 'win32' && !!meeting && id === 'gigaam4',
        )
        return
      }
    } catch (error) {
      if (!(error instanceof OutputTruncated)) throw error
    }
    if (depth >= 3 || end - start < 4 * SAMPLE_RATE)
      throw new Error('Local transcription did not complete')
    const cut = windowEnd(samples, start, Math.floor((end - start) / 2))
    await decode(start, cut, depth + 1)
    await decode(cut, end, depth + 1)
  }
  let start = 0
  while (start < samples.length) {
    const end = windowEnd(samples, start, limit)
    await decode(start, end)
    start = end
  }
  return segments
}

const activity = new Activity()
async function handle(request: Request) {
  if ('dir' in request && request.fallback) configureModelFallback(request.dir, request.fallback)
  switch (request.op) {
    case 'stats':
      return {
        backend: loaded?.model.backend,
        device: loaded?.model.device.description,
        rss: process.memoryUsage.rss(),
      }
    case 'localVad':
      return activity.detectLocalSpeech(request.dir, request.samples, request.offset)
    case 'open':
      if (request.cuda) {
        await import('transcribe-cpp')
        await loadCuda(request.dir)
        return activity.open(request.dir, request.silence, request.separate, 'cuda')
      }
      return activity.open(request.dir, request.silence, request.separate)
    case 'detect':
      return activity.detect(request.samples, request.offset)
    case 'separate': {
      const regions = await activity.separate(
        request.samples,
        request.offset,
        request.voice,
        request.boundary,
      )
      return { regions, backend: activity.separationBackend }
    }
    case 'warm':
      await sessionFor(request.path, request.backend)
      return
    case 'recognize':
      return recognize(request)
  }
}
let running: Promise<unknown> | undefined
process.on('disconnect', () => process.exit(0))
process.on('message', async (request: Request | 'dispose') => {
  if (request === 'dispose') {
    controller.abort()
    await running?.catch(() => {})
    activity.close()
    loaded?.pool.dispose()
    process.disconnect()
    return
  }
  try {
    running = handle(request)
    const value = await running
    if (process.connected) process.send!({ value })
  } catch (error) {
    if (process.connected)
      process.send!({ error: error instanceof Error ? error.message : String(error) })
  } finally {
    running = undefined
  }
})
