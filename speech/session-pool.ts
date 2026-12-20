import { availableParallelism, freemem } from 'node:os'
import type { BackendInfo, Session, TranscribeModel } from 'transcribe-cpp'

export type Decoder = { readonly model: TranscribeModel; readonly session: Session }

// libtranscribe permits one active compute per model, even across sessions.
// Keep the extra models in the same child as the first, sharing its CUDA
// context and idle deadline. Never allocate them for single-window requests.
export class SessionPool {
  private readonly decoders: Decoder[]
  private capacity: number
  get size() {
    return this.decoders.length
  }

  constructor(
    private readonly path: string,
    model: TranscribeModel,
    private readonly adapter?: BackendInfo,
  ) {
    const cores = availableParallelism()
    const gib = 1024 ** 3
    const available =
      adapter?.deviceType === 'gpu'
        ? Math.min(Math.floor(adapter.memoryFree / (2 * gib)), Math.floor(cores / 2))
        : model.device.deviceType === 'cpu'
          ? Math.min(Math.floor(freemem() / (2 * gib)), Math.floor(cores / 8))
          : 1
    // libuv supplies four compute threads by default. Allow at least 2 GiB
    // of free memory per model, including native scratch buffers.
    this.capacity = Math.max(1, Math.min(4, available))
    this.decoders = [{ model, session: model.createSession() }]
  }

  private async expand(count: number) {
    if (this.decoders.length >= Math.min(count, this.capacity)) return
    const { TranscribeModel } = await import('transcribe-cpp')
    while (this.decoders.length < Math.min(count, this.capacity)) {
      let model: TranscribeModel | undefined
      try {
        model = await TranscribeModel.load(
          this.path,
          this.adapter ? { device: this.adapter } : { backend: 'cpu' },
        )
        const session = model.createSession({ nThreads: this.adapter ? 1 : 4 })
        this.decoders.push({ model, session })
      } catch (error) {
        model?.dispose()
        if (!(error instanceof Error)) throw error
        // Allocation is optional. Retain the working device if memory is tight.
        this.capacity = this.decoders.length
      }
    }
  }

  async run<T>(
    inputs: readonly Uint8Array[],
    decode: (decoder: Decoder, pcm: Uint8Array) => Promise<T>,
  ) {
    await this.expand(inputs.length)
    let cursor = 0
    const results: T[] = []
    const tasks = this.decoders.slice(0, inputs.length).map(async (decoder) => {
      while (cursor < inputs.length) {
        const index = cursor++
        results[index] = await decode(decoder, inputs[index])
      }
    })
    // Wait for every native call before releasing or replacing a failed model.
    const settled = await Promise.allSettled(tasks)
    for (const result of settled) if (result.status === 'rejected') throw result.reason
    return results
  }

  dispose() {
    for (const { session, model } of this.decoders) {
      session.dispose()
      model.dispose()
    }
  }
}
