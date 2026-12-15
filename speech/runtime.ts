import { fork } from 'node:child_process'
import { addAbortListener } from 'node:events'
import { join } from 'node:path'
import type { Region } from './activity'
import type { TranscribeOptions } from './types'

export type LocalRequest = {
  op: 'recognize' | 'warm'
  path: string
  model: Exclude<TranscribeOptions['model'], 'openai'>
  pcm: Uint8Array
  language: TranscribeOptions['language']
  cpu?: boolean
}
export type Request =
  | LocalRequest
  | { op: 'open'; dir: string; silence: boolean; separate: boolean }
  | { op: 'detect'; samples: Float32Array; offset: number }
  | { op: 'separate'; samples: Float32Array; offset: number; voice: Region[]; retainFrom: number }

const live = new Set<SpeechProcess>()
export class ProcessLost extends Error {
  constructor() {
    super('Процесс распознавания завершился. Повторите расшифровку.')
  }
}
// libtranscribe registers a process-wide Koffi log callback. It must not outlive
// its JS isolate. Never load it into the Electron main process or a worker thread.
export class SpeechProcess {
  private pending?: { resolve: (value: unknown) => void; reject: (error: Error) => void }
  private closed = false
  private exited: Promise<void>
  constructor(
    private readonly child = fork(join(__dirname, 'speech-worker.cjs'), [], {
      execArgv: [],
      env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' },
      serialization: 'advanced',
      stdio: ['ignore', 'ignore', 'ignore', 'ipc'],
    }),
  ) {
    live.add(this)
    child.on('message', (message: { value: unknown } | { error: string }) => {
      const task = this.pending
      this.pending = undefined
      if (!task) return
      if ('error' in message) task.reject(Error(message.error))
      else task.resolve(message.value)
    })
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
  async run<T>(request: Request, signal?: AbortSignal) {
    signal?.throwIfAborted()
    if (!this.alive) throw new ProcessLost()
    if (this.pending) throw Error('Concurrent speech request')
    const abort = signal && addAbortListener(signal, () => void this.close())
    // One RPC is at most one audio window, never an entire meeting.
    const watchdog = setTimeout(() => void this.close(), 5 * 60_000).unref()
    try {
      const value = await this.send<T>(request)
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
  private send<T>(request: Request) {
    return new Promise<T>((resolve, reject) => {
      this.pending = { resolve: (value) => resolve(value as T), reject }
      try {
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

// One isolated session per job detects speech and local turn boundaries.
export class SpeechActivity {
  private process?: SpeechProcess
  private separateSpeakers = false
  private silence = false
  async open(dir: string, silence: boolean, separate: boolean, signal?: AbortSignal) {
    signal?.throwIfAborted()
    if (!silence && !separate) return
    this.process = new SpeechProcess()
    this.separateSpeakers = separate
    this.silence = silence
    await this.process.run({ op: 'open', dir, silence, separate }, signal)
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
    retainFrom: number,
    signal?: AbortSignal,
  ) {
    signal?.throwIfAborted()
    if (!this.process || !this.separateSpeakers || !voice.length) return voice
    return this.process.run<Region[]>({ op: 'separate', samples, offset, voice, retainFrom }, signal)
  }
  close() {
    void this.process?.close()
    this.process = undefined
  }
}
