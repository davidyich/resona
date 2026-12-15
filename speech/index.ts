import { addAbortListener } from 'node:events'
import { ProcessLost, SpeechProcess, shutdown, type LocalRequest } from './runtime'
import { resolveModel } from './models.js'
import { transcribeOpenAI } from './openai.js'
import {
  SAMPLE_RATE,
  whisperModels,
  type DictationModel,
  type Segment,
  type TranscribeOptions,
} from './types.js'

export { installModel, listModels } from './models.js'
export type { ModelId, Segment, TranscribeOptions, TranscriptionModelId } from './types.js'

let closing = false

// Keep the meeting model resident between phrases even while dictating.
class Recognizer {
  constructor(private idleMs: number) {}
  private queue: Promise<void> = Promise.resolve()
  private idleTimer?: NodeJS.Timeout
  private worker?: SpeechProcess
  private path?: string
  run(request: LocalRequest, signal?: AbortSignal) {
    const task = this.queue.then(async () => {
      signal?.throwIfAborted()
      clearTimeout(this.idleTimer)
      // End the previous native allocator as well as its model on a switch.
      // Windows memory maps must be released before opening the next file.
      if (this.worker && this.path !== request.path) await this.worker.close()
      for (let attempt = 0; ; attempt++) {
        signal?.throwIfAborted()
        if (closing) throw Error('Resona завершает работу')
        if (!this.worker?.alive) {
          this.worker = new SpeechProcess()
          this.path = request.path
        }
        const process = this.worker
        try {
          return await process.run<Segment[]>({ ...request, cpu: attempt > 0 }, signal)
        } catch (err) {
          signal?.throwIfAborted()
          if (!(err instanceof ProcessLost) || closing || attempt || request.op === 'warm') throw err
          // Replay just the failed chunk once on CPU, never the whole recording.
        } finally {
          if (!closing && process.alive) {
            this.idleTimer = setTimeout(() => {
              if (this.worker === process) this.worker = undefined
              void process.close()
            }, this.idleMs)
            this.idleTimer.unref()
          }
        }
      }
    })
    this.queue = task.then(
      () => {},
      () => {},
    )
    if (!signal) return task
    // A canceled waiter can leave immediately. The queue still owns the worker
    // until its current request has finished or the worker has exited.
    return new Promise<Segment[]>((resolve, reject) => {
      const abort = addAbortListener(signal, () => reject(signal.reason))
      void task.then(
        (segments) => {
          abort[Symbol.dispose]()
          resolve(segments)
        },
        (error) => {
          abort[Symbol.dispose]()
          reject(error)
        },
      )
    })
  }
  clear() {
    clearTimeout(this.idleTimer)
  }
}
const meeting = new Recognizer(15000)
const dictation = new Recognizer(60000)

export function closeSpeech() {
  closing = true
  meeting.clear()
  dictation.clear()
  return shutdown()
}

export async function warmDictation(dir: string, model: DictationModel) {
  const path = await resolveModel(dir, model)
  if (path) await dictation.run({ op: 'warm', path, model, pcm: new Uint8Array(), language: 'auto' })
}

export async function transcribe(opts: TranscribeOptions): Promise<Segment[]> {
  const { dir, model, pcm, language, signal } = opts
  signal?.throwIfAborted()
  if (pcm.length % 2 !== 0 || pcm.length > 300 * SAMPLE_RATE * 2) {
    throw new Error('Expected up to five minutes of mono 16 kHz signed 16-bit PCM')
  }
  if (pcm.length === 0) return []
  if (model === 'openai') return transcribeOpenAI(opts)
  if (model === 'gigaam' && language === 'en') throw new Error('GigaAM v3 E2E RNNT supports Russian')

  const path = await resolveModel(dir, model)
  signal?.throwIfAborted()
  if (!path) throw new Error(`Speech model is not installed (${model})`)
  return (opts.meeting || whisperModels.some((id) => id === model) ? meeting : dictation).run(
    {
      op: 'recognize',
      path,
      model,
      pcm,
      language,
    },
    signal,
  )
}
