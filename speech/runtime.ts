import { fork } from 'node:child_process'
import { addAbortListener } from 'node:events'
import { join } from 'node:path'
import type { BackendPolicy, SpeechDevice } from './backend'
import type { Region } from './activity'
import { modelFallbackFor } from './models'
import type { TranscribeOptions } from './types'

export type LocalRequest = {
  op: 'recognize' | 'warm'
  path: string
  model: Exclude<TranscribeOptions['model'], 'openai'>
  pcm: Uint8Array
  following?: readonly Uint8Array[]
  language: TranscribeOptions['language']
  backend?: BackendPolicy
  cudaRoot?: string
  meeting?: boolean
}
export type LocalVadRequest = {
  op: 'localVad'
  dir: string
  fallback?: string
  samples: Float32Array
  offset: number
}
export type Request =
  | LocalRequest
  | LocalVadRequest
  | { op: 'stats' }
  | { op: 'open'; dir: string; fallback?: string; silence: boolean; separate: boolean; cuda?: boolean }
  | { op: 'detect'; samples: Float32Array; offset: number }
  | { op: 'separate'; samples: Float32Array; offset: number; voice: Region[]; boundary: number }

const live = new Set<SpeechProcess>()
export class ProcessLost extends Error {
  constructor() {
    super('Процесс распознавания завершился. Повторите расшифровку.')
  }
}
// libtranscribe registers a process-wide Koffi log callback. It must not outlive
// its JS isolate. Never load it into the Electron main process or a worker thread.
export class SpeechProcess {
  private pending?: {
    onDevice?: (device: SpeechDevice) => void
    resolve: (value: unknown) => void
    reject: (error: Error) => void
  }
  private closed = false
  private exited: Promise<void>
  constructor(
    private readonly child = fork(join(__dirname, 'speech-worker.cjs'), [], {
      execArgv: [],
      // GigaAM normally spins a host core for the duration of a GPU dispatch
      // to avoid clock changes on macOS. This just wastes a core on Windows.
      env: {
        ...process.env,
        ELECTRON_RUN_AS_NODE: '1',
        ...(process.platform === 'win32' && { TRANSCRIBE_GIGAAM_NO_KEEP_WARM: '1' }),
      },
      serialization: 'advanced',
      stdio: ['ignore', 'ignore', 'ignore', 'ipc'],
    }),
  ) {
    live.add(this)
    child.on(
      'message',
      (message: { value: unknown } | { error: string } | { device: SpeechDevice }) => {
        const task = this.pending
        if (!task) return
        if ('device' in message) {
          task.onDevice?.(message.device)
          return
        }
        this.pending = undefined
        if ('error' in message) task.reject(Error(message.error))
        else task.resolve(message.value)
      },
    )
    this.exited = new Promise<void>((resolve) => {
      // A disconnected fork can exit without a subsequent close event. Waiting
      // only for close retains the entire worker in live and blocks shutdown.
      // Failed spawns, on the other hand, may only emit close.
      const finish = () => {
        child.off('exit', finish)
        child.off('close', finish)
        this.fail()
        live.delete(this)
        resolve()
      }
      child.once('exit', finish)
      child.once('close', finish)
    })
    // Losing IPC does not imply the native process has exited. Use the same
    // bounded teardown as cancellation, even if a model call is stuck.
    child.on('error', () => void this.close())
    child.once('disconnect', () => void this.close())
  }
  private fail() {
    this.closed = true
    this.pending?.reject(new ProcessLost())
    this.pending = undefined
  }
  get alive() {
    return !this.closed && this.child.connected
  }
  async run<T>(request: Request, signal?: AbortSignal, onDevice?: (device: SpeechDevice) => void) {
    signal?.throwIfAborted()
    if (!this.alive) throw new ProcessLost()
    if (this.pending) throw Error('Concurrent speech request')
    const abort = signal && addAbortListener(signal, () => void this.close())
    // A group only spans one bounded preparation window of a meeting.
    // Bound a stalled GPU/driver
    // attempt separately so a usable CPU can pick up the same audio.
    const timeout =
      request.op === 'recognize' && (request.backend === 'vulkan' || request.backend === 'cuda')
        ? 90_000
        : 5 * 60_000
    const watchdog = setTimeout(() => void this.close(), timeout).unref()
    try {
      const value = await this.send<T>(request, onDevice)
      signal?.throwIfAborted()
      return value
    } catch (error) {
      if (signal?.aborted) {
        await this.close()
        signal.throwIfAborted()
      }
      throw error
    } finally {
      clearTimeout(watchdog)
      abort?.[Symbol.dispose]()
    }
  }
  private send<T>(request: Request, onDevice?: (device: SpeechDevice) => void) {
    return new Promise<T>((resolve, reject) => {
      this.pending = { onDevice, resolve: (value) => resolve(value as T), reject }
      try {
        // VAD and speaker separation resolve their weights inside the child.
        if ('dir' in request) request = { ...request, fallback: modelFallbackFor(request.dir) }
        this.child.send(request, (err) => {
          if (err) void this.close()
        })
      } catch {
        void this.close()
      }
    })
  }
  close() {
    if (!this.closed) {
      this.fail()
      const timer = setTimeout(() => this.child.kill('SIGKILL'), 2500)
      timer.unref()
      void this.exited.then(() => clearTimeout(timer))
      try {
        if (this.child.connected) this.child.send('dispose', () => {})
      } catch {
        // IPC can close between the connected check and send.
        this.child.kill('SIGKILL')
      }
    }
    return this.exited
  }
}
export async function shutdown() {
  await Promise.all([...live].map((p) => p.close()))
}

type ActivityWorker = Pick<SpeechProcess, 'run' | 'close'>

// The CUDA build's CPU kernels slow Silero down. Keep speech detection on
// the bundled CPU runtime when Sortformer uses the optional CUDA provider.
export class SpeechActivity {
  separationBackend?: string
  private process?: ActivityWorker
  private cudaSpeaker?: ActivityWorker
  private dir = ''
  private separateSpeakers = false
  private silence = false
  constructor(private readonly createWorker: () => ActivityWorker = () => new SpeechProcess()) {}
  async open(dir: string, silence: boolean, separate: boolean, signal?: AbortSignal, cuda = false) {
    signal?.throwIfAborted()
    if (!silence && !separate) return
    this.dir = dir
    this.separateSpeakers = separate
    this.silence = silence
    if (cuda && separate) {
      try {
        this.cudaSpeaker = this.createWorker()
        await this.cudaSpeaker.run(
          { op: 'open', dir, silence: false, separate: true, cuda: true },
          signal,
        )
      } catch {
        await this.cudaSpeaker?.close()
        this.cudaSpeaker = undefined
        signal?.throwIfAborted()
      }
    }
    if (this.cudaSpeaker && !silence) return
    await this.openStandard(signal)
  }
  private async openStandard(signal?: AbortSignal) {
    this.process ??= this.createWorker()
    await this.process.run(
      {
        op: 'open',
        dir: this.dir,
        silence: this.silence,
        separate: this.separateSpeakers && !this.cudaSpeaker,
      },
      signal,
    )
    return this.process
  }
  async detect(samples: Float32Array, offset: number, signal?: AbortSignal) {
    signal?.throwIfAborted()
    if (!this.process || !this.silence) return [{ first: offset, end: offset + samples.length }]
    return this.process.run<Region[]>({ op: 'detect', samples, offset }, signal)
  }
  async separate(
    samples: Float32Array,
    offset: number,
    voice: Region[],
    boundary: number,
    signal?: AbortSignal,
  ) {
    signal?.throwIfAborted()
    const worker = this.cudaSpeaker ?? this.process
    if (!worker || !this.separateSpeakers || !voice.length) return voice
    const run = (worker: ActivityWorker) =>
      worker.run<{ regions: Region[]; backend: string }>(
        { op: 'separate', samples, offset, voice, boundary },
        signal,
      )
    let result
    try {
      result = await run(worker)
    } catch (error) {
      // A native driver crash bypasses the in-process CPU retry. Replay this
      // window exactly once with the bundled provider, unless cancelled.
      if (!this.cudaSpeaker || !(error instanceof ProcessLost)) throw error
      await this.cudaSpeaker.close()
      this.cudaSpeaker = undefined
      signal?.throwIfAborted()
      result = await run(await this.openStandard(signal))
    }
    this.separationBackend = result.backend
    return result.regions
  }
  close() {
    void this.cudaSpeaker?.close()
    this.cudaSpeaker = undefined
    void this.process?.close()
    this.process = undefined
  }
}
