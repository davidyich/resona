import { addAbortListener } from 'node:events'
import {
  ProcessLost,
  SpeechProcess,
  shutdown,
  type LocalRequest,
  type LocalVadRequest,
} from './runtime'
import { cudaSupported, cudaDir } from './cuda-pack'
import { existsSync } from 'node:fs'
import { backendForModel, type BackendPolicy, type SpeechDevice } from './backend'
import type { Region } from './activity'
import { resolveModel } from './models.js'
import { transcribeOpenAI } from './openai.js'
import {
  SAMPLE_RATE,
  meetingWindowBatch,
  whisperModels,
  type DictationModel,
  type Segment,
  type TranscribeOptions,
} from './types.js'

export { installModel, listModels } from './models.js'
export type { ModelId, Segment, TranscribeOptions, TranscriptionModelId } from './types.js'

let closing = false

// Keep the meeting model resident between phrases even while dictating.
export class Recognizer {
  private retries = new WeakMap<AbortSignal, 'vulkan' | 'cpu'>()
  private cuda = false
  constructor(
    private idleMs: number,
    private isMeeting: boolean,
    private platform = process.platform,
    private createWorker: () => Pick<SpeechProcess, 'run' | 'close' | 'alive'> = () =>
      new SpeechProcess(),
  ) {}
  private queue: Promise<void> = Promise.resolve()
  private idleTimer?: NodeJS.Timeout
  private worker?: Pick<SpeechProcess, 'run' | 'close' | 'alive'>
  private path?: string
  run<T = Segment[]>(
    request: LocalRequest | LocalVadRequest,
    signal?: AbortSignal,
    onDevice?: (device: SpeechDevice) => void,
  ) {
    const task = this.queue.then(async () => {
      signal?.throwIfAborted()
      clearTimeout(this.idleTimer)
      // End the previous native allocator as well as its model on a switch.
      // Windows memory maps must be released before opening the next file.
      if (this.worker && request.op !== 'localVad' && this.path && this.path !== request.path)
        await this.worker.close()
      const policy =
        request.op === 'localVad'
          ? 'cpu'
          : backendForModel(
              request.model,
              this.isMeeting,
              this.platform,
              process.env.RESONA_GIGAAM_BACKEND,
              !!request.cudaRoot,
            )
      let backend: BackendPolicy = policy
      if (signal && (policy === 'vulkan' || policy === 'cuda'))
        backend = this.retries.get(signal) ?? policy
      for (let attempt = 0; ; attempt++) {
        signal?.throwIfAborted()
        if (closing) throw Error('Resona завершает работу')
        if (this.worker?.alive && this.cuda !== (backend === 'cuda')) {
          await this.worker.close()
          signal?.throwIfAborted()
        }
        if (!this.worker?.alive) {
          this.cuda = backend === 'cuda'
          this.worker = this.createWorker()
          this.path = undefined
        }
        if (request.op !== 'localVad') this.path = request.path
        const worker = this.worker
        let actual: SpeechDevice | undefined
        try {
          return await worker.run<T>(
            request.op === 'localVad' ? request : { ...request, backend, meeting: this.isMeeting },
            signal,
            (device) => {
              actual = device
              if (!signal?.aborted)
                onDevice?.(
                  (policy === 'cuda' || policy === 'vulkan') && policy !== backend && !device.fallback
                    ? { ...device, fallback: backend === 'cpu' ? 'vulkan' : 'cuda' }
                    : device,
                )
            },
          )
        } catch (err) {
          signal?.throwIfAborted()
          if (closing || request.op === 'warm') throw err
          // Replay the same window and remember the working lane for this job.
          // An unavailable driver must not cause repeated loads for every phrase.
          if (backend === 'cuda' || (backend === 'vulkan' && (!actual || actual.gpu))) {
            backend = backend === 'cuda' ? 'vulkan' : 'cpu'
            if (signal) this.retries.set(signal, backend)
          } else if (!attempt && err instanceof ProcessLost) backend = 'cpu'
          else throw err
          await worker.close()
        } finally {
          if (this.worker === worker) this.armIdleRelease()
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
    return new Promise<T>((resolve, reject) => {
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
  private holds = 0
  private armIdleRelease() {
    this.clear()
    const worker = this.worker
    if (closing || !worker?.alive || this.holds) return
    this.idleTimer = setTimeout(() => {
      if (this.worker === worker) this.worker = undefined
      void worker.close()
    }, this.idleMs)
    this.idleTimer.unref()
  }
  retain() {
    this.clear()
    this.holds++
    return () => {
      this.holds--
      this.armIdleRelease()
    }
  }
  clear() {
    clearTimeout(this.idleTimer)
  }
}
const meeting = new Recognizer(15000, true)
const dictation = new Recognizer(60000, false)
// Do not tear down the model while a slow speaker pass is preparing the next window.
export const retainMeetingModel = () => meeting.retain()

// Each local decoder can reuse Silero on its own queue. Speaker separation
// keeps its own per-recording state in SpeechActivity.
export function detectLocalSpeech(
  dir: string,
  samples: Float32Array,
  offset: number,
  isMeeting: boolean,
  signal?: AbortSignal,
) {
  return (isMeeting ? meeting : dictation).run<Region[]>(
    { op: 'localVad', dir, samples, offset },
    signal,
  )
}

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
  const { model, pcm, language, signal } = opts
  signal?.throwIfAborted()
  if (pcm.length % 2 !== 0 || pcm.length > 300 * SAMPLE_RATE * 2) {
    throw new Error('Expected up to five minutes of mono 16 kHz signed 16-bit PCM')
  }
  if (pcm.length === 0) return []
  if (model === 'openai') return transcribeOpenAI(opts)
  if (model === 'gigaam' && language === 'en') throw new Error('GigaAM v3 E2E RNNT supports Russian')

  return (await transcribeLocal({ ...opts, model }, []))[0]
}

// Preserve the exact boundaries and order chosen by VAD and Sortformer.
// Groups share one RPC, cancellation and the recording's backend fallback.
export async function transcribeWindows(opts: Omit<TranscribeOptions, 'pcm'>, windows: Buffer[]) {
  if (!windows.length) return []
  const [pcm, ...following] = windows
  if (!following.length) return [await transcribe({ ...opts, pcm })]
  if (
    opts.model !== 'gigaam4' ||
    !opts.meeting ||
    windows.length > meetingWindowBatch ||
    windows.some((input) => !input.length || input.length % 2 || input.length > 28 * SAMPLE_RATE * 2)
  )
    throw new RangeError('Invalid GigaAM meeting windows')
  return transcribeLocal({ ...opts, model: opts.model, pcm }, following)
}

async function transcribeLocal(
  opts: TranscribeOptions & { model: LocalRequest['model'] },
  following: Buffer[],
): Promise<Segment[][]> {
  const { dir, model, pcm, language, signal } = opts
  const path = opts.localPath ?? (await resolveModel(dir, model))
  signal?.throwIfAborted()
  if (!path) throw new Error(`Speech model is not installed (${model})`)
  const recognizer = opts.meeting || whisperModels.some((id) => id === model) ? meeting : dictation
  const request: LocalRequest = {
    op: 'recognize',
    ...(opts.meeting &&
      model === 'gigaam4' &&
      cudaSupported() &&
      existsSync(cudaDir(dir)) && { cudaRoot: dir }),
    path,
    model,
    pcm,
    language,
  }
  if (following.length)
    return recognizer.run<Segment[][]>({ ...request, following }, signal, opts.onDevice)
  return [await recognizer.run(request, signal, opts.onDevice)]
}
