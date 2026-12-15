import { Activity } from './activity'
import type { Request, LocalRequest } from './runtime'
import type { TranscribeModel, Session, TranscriptionResult } from 'transcribe-cpp'
import { normalizeSegment } from './openai.js'
import { SAMPLE_RATE, type Segment } from './types.js'

let loaded: { path: string; model: TranscribeModel; session: Session } | undefined

async function sessionFor(path: string, cpu = false) {
  if (loaded?.path === path) return loaded
  if (loaded) {
    loaded.session.dispose()
    loaded.model.dispose()
    loaded = undefined
  }
  const { TranscribeModel } = await import('transcribe-cpp')
  let model: TranscribeModel
  try {
    model = await TranscribeModel.load(path, cpu ? { backend: 'cpu' } : undefined)
  } catch {
    model = await TranscribeModel.load(path, { backend: 'cpu' })
  }
  try {
    loaded = { path, model, session: model.createSession() }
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
    }
    const timed = normalizeSegment(offset + first, offset + last, result.text, end)
    segments.push(timed ?? { start: offset, end, text: result.text.trim() })
  }
}

const controller = new AbortController()
async function recognize({ path, pcm, language, model: id, cpu }: LocalRequest): Promise<Segment[]> {
  const samples = new Float32Array(pcm.byteLength / 2)
  const view = new DataView(pcm.buffer, pcm.byteOffset, pcm.byteLength)
  let hasAudio = false
  for (let index = 0; index < samples.length; index++) {
    samples[index] = view.getInt16(index * 2, true) / 32768
    hasAudio ||= samples[index] !== 0
  }
  if (!hasAudio) return []

  const { model, session } = await sessionFor(path, cpu)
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
    const window = samples.subarray(start, end)
    if (!window.some((sample) => sample !== 0)) return
    try {
      const result = await session.run(window, options)
      if (result.aborted) throw new Error('Local transcription did not complete')
      if (!result.truncated) {
        appendResult(segments, result, start, end)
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
  switch (request.op) {
    case 'open':
      return activity.open(request.dir, request.silence, request.separate)
    case 'detect':
      return activity.detect(request.samples, request.offset)
    case 'separate':
      return activity.separate(request.samples, request.offset, request.voice, request.retainFrom)
    case 'warm':
      await sessionFor(request.path, request.cpu)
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
    loaded?.session.dispose()
    loaded?.model.dispose()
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
