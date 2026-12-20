import { createHash, randomUUID } from 'node:crypto'
import { createWriteStream } from 'node:fs'
import { mkdir, rename, rm } from 'node:fs/promises'
import { dirname, resolve } from 'node:path'
import { Readable, Transform } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import type { LocalModelId, ModelId } from './types.js'
import { isDetached, isModelFile, modelFallbackFor } from './model-storage.js'

export { configureModelFallback, modelFallbackFor } from './model-storage.js'

const models = {
  silero: {
    repo: 'silero-vad-v6.2-gguf',
    revision: '97bbd75179f535e4708bccdf61e9278b8b60dfc7',
    filename: 'silero-vad-v6.2-F32.gguf',
    bytes: 1_241_056,
    sha256: '0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6',
  },
  sortformer: {
    repo: 'diar_streaming_sortformer_4spk-v2.1-gguf',
    revision: '60ebab3ef7cae9869be0abcde13360347e96ba03',
    filename: 'diar_streaming_sortformer_4spk-v2.1-Q8_0.gguf',
    bytes: 139310336,
    sha256: 'a5dacdc650790266c7a362e54e6bf51952015487edaa606c4e11632bc32442a9',
  },
  whisper: {
    repo: 'whisper-large-v3-gguf',
    revision: 'e3e29bee6389c7da4a141406f07bb80ddac5337c',
    filename: 'whisper-large-v3-Q8_0.gguf',
    bytes: 0x6376f940,
    sha256: '2fa1a5f179f8a511a53e2108db270aa4af3ce08cd976af4180e2854666bb4ba3',
  },
  whisperTurbo: {
    repo: 'whisper-large-v3-turbo-gguf',
    revision: '18ada752005f5fddef499256f9a458d0b37a203a',
    filename: 'whisper-large-v3-turbo-Q5_K_M.gguf',
    bytes: 619_628_096,
    sha256: '06fc9923c09fb3ae878ea12c34d1be3ed18fad039ab14b4b045c7b6c40af56b2',
  },
  whisperSmall: {
    repo: 'whisper-small-gguf',
    revision: '4afdc7942ecf1997f359deae48a63506b062eac4',
    filename: 'whisper-small-Q8_0.gguf',
    bytes: 269_751_136,
    sha256: '9b9c8811bbcc82a7766f0fb0925614bdacb0923b2cc630daeac17108b655b860',
  },
  parakeet: {
    repo: 'parakeet-ultra-gguf',
    revision: '39eeb55181f0d354fd934f06e92fd8d5037fed8e',
    filename: 'parakeet-ultra-Q8_0.gguf',
    bytes: 740_363_168,
    sha256: '007a59761e9258779f189df396b50d12b83bb5b79e66df4b955c230d2f2a0a59',
  },
  gigaam: {
    repo: 'gigaam-v3-e2e-rnnt-gguf',
    revision: 'f719d70812344f4d0fb8c11c0887b190501a7465',
    filename: 'gigaam-v3-e2e-rnnt-Q8_0.gguf',
    bytes: 273_724_832,
    sha256: '78d63b47723b7f8d78c6113a6ef983b5a86e2a86f6c273e1f5cb6967b1c4467a',
  },
  gigaam4: {
    repo: 'gigaam-v4-e2e-rnnt-gguf',
    revision: '442d9ac7b0e71f6db48ad8021600a51bf48509c8',
    filename: 'gigaam-v4-e2e-rnnt-Q8_0.gguf',
    bytes: 255_076_352,
    sha256: 'debd6179b9948beba5c60c0944285e577f732610dd50dee1233884e4b46e3e29',
  },
} as const satisfies Record<LocalModelId, object>

export async function resolveLocalModel(dir: string, id: LocalModelId): Promise<string | undefined> {
  const { filename, bytes } = models[id]
  const path = resolve(dir, filename)
  return (await isModelFile(path, bytes)) ? path : undefined
}

export async function resolveModel(dir: string, id: LocalModelId): Promise<string | undefined> {
  const local = await resolveLocalModel(dir, id)
  if (local) return local
  const source = modelFallbackFor(dir)
  return source && !(await isDetached(dir, id)) ? resolveLocalModel(source, id) : undefined
}

export type ModelInfo = {
  readonly id: ModelId
  readonly installed: boolean
  readonly bytes: number
  readonly borrowed?: boolean
  readonly detached?: boolean
}

export async function listModels(dir: string): Promise<ModelInfo[]> {
  const source = modelFallbackFor(dir)
  const localModels = await Promise.all(
    (Object.keys(models) as LocalModelId[]).map(async (id) => {
      const bytes = models[id].bytes
      if (await resolveLocalModel(dir, id)) return { id, bytes, installed: true }
      if (!source || !(await resolveLocalModel(source, id))) return { id, bytes, installed: false }
      return (await isDetached(dir, id))
        ? { id, bytes, installed: false, detached: true }
        : { id, bytes, installed: true, borrowed: true }
    }),
  )
  return [...localModels, { id: 'openai', installed: true, bytes: 0 }]
}

type Progress = (fraction: number, bytesPerSecond?: number) => void
type Subscriber = {
  progress: Progress
  resolve: () => void
  reject: (error: unknown) => void
}
type Install = {
  controller: AbortController
  subscribers: Set<Subscriber>
  promise: Promise<void>
  fraction: number
  bytesPerSecond: number
}
const installs = new Map<string, Install>()

async function downloadModel(
  destination: string,
  id: LocalModelId,
  onProgress: Progress,
  signal: AbortSignal,
): Promise<void> {
  const { repo, revision, filename, bytes, sha256 } = models[id]
  await mkdir(dirname(destination), { recursive: true, mode: 0o700 })
  const url = `https://huggingface.co/handy-computer/${repo}/resolve/${revision}/${filename}`
  const temporary = `${destination}.${randomUUID()}.partial`
  try {
    const response = await fetch(url, { signal })
    if (!response.ok || !response.body) {
      await response.body?.cancel()
      throw new Error(`Model download failed (HTTP ${response.status})`)
    }
    const hash = createHash('sha256')
    let downloaded = 0
    let lastProgressAt = performance.now()
    let lastProgressBytes = 0
    let speed = 0
    const verify = new Transform({
      transform(chunk: Buffer, _encoding, callback) {
        downloaded += chunk.length
        if (downloaded > bytes) {
          callback(new Error('Model download exceeds the expected size'))
          return
        }
        hash.update(chunk)
        const progress = downloaded / bytes
        const now = performance.now()
        const elapsed = now - lastProgressAt
        if (elapsed >= 300 && progress < 1) {
          const currentSpeed = ((downloaded - lastProgressBytes) * 1000) / elapsed
          speed = speed ? speed * 0.65 + currentSpeed * 0.35 : currentSpeed
          lastProgressAt = now
          lastProgressBytes = downloaded
          onProgress(progress, speed)
        }
        callback(null, chunk)
      },
    })
    await pipeline(
      Readable.fromWeb(response.body as import('node:stream/web').ReadableStream),
      verify,
      createWriteStream(temporary, { flags: 'wx', mode: 0o600 }),
      { signal },
    )
    if (downloaded !== bytes || hash.digest('hex') !== sha256) {
      throw new Error('Model download did not match its expected SHA-256 and size')
    }
    signal.throwIfAborted()
    await rename(temporary, destination)
  } finally {
    await rm(temporary, { force: true })
  }
}

export async function installModel(
  dir: string,
  id: ModelId,
  onProgress: Progress,
  signal?: AbortSignal,
): Promise<void> {
  signal?.throwIfAborted()
  const installed = id === 'openai' || (await resolveModel(dir, id))
  signal?.throwIfAborted()
  if (installed) {
    onProgress(1)
    return
  }
  const destination = resolve(dir, models[id].filename)
  let install = installs.get(destination)
  if (!install || install.controller.signal.aborted) {
    const previous = install?.promise.catch(() => {})
    const controller = new AbortController()
    const subscribers = new Set<Subscriber>()
    const downloadSignal = AbortSignal.any([controller.signal, AbortSignal.timeout(60 * 60 * 1000)])
    const publish = (fraction: number, bytesPerSecond = 0) => {
      active.fraction = fraction
      active.bytesPerSecond = bytesPerSecond
      for (const subscriber of subscribers) subscriber.progress(fraction, bytesPerSecond)
    }
    const promise = Promise.resolve(previous)
      .then(() => {
        downloadSignal.throwIfAborted()
        return downloadModel(destination, id, publish, downloadSignal)
      })
      .then(() => publish(1))
      .finally(() => {
        if (installs.get(destination) === active) installs.delete(destination)
      })
    const active: Install = { controller, subscribers, promise, fraction: 0, bytesPerSecond: 0 }
    void promise.then(
      () => {
        for (const subscriber of subscribers) subscriber.resolve()
      },
      (error: unknown) => {
        for (const subscriber of subscribers) subscriber.reject(error)
      },
    )
    installs.set(destination, active)
    install = active
  }
  const active = install
  const progress = (fraction: number, bytesPerSecond = 0) => {
    if (!signal?.aborted) {
      try {
        onProgress(fraction, bytesPerSecond)
      } catch {
        // A consumer going away does not affect a shared download.
      }
    }
  }
  let subscriber!: Subscriber
  const onAbort = () => subscriber.reject(signal?.reason)
  const result = new Promise<void>((complete, reject) => {
    subscriber = { progress, resolve: complete, reject }
    active.subscribers.add(subscriber)
    signal?.addEventListener('abort', onAbort, { once: true })
  })
  progress(active.fraction, active.bytesPerSecond)
  try {
    await result
  } finally {
    signal?.removeEventListener('abort', onAbort)
    active.subscribers.delete(subscriber)
    if (signal?.aborted && active.subscribers.size === 0) {
      active.controller.abort(signal.reason)
      await active.promise.catch(() => {})
    }
  }
}
