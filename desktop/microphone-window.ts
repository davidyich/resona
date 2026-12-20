// The native helper timestamps both tracks on the recording clock, in ms.
// A dictation consumes only the samples inside the key-down/key-up interval.
// In particular, WASAPI can deliver the final microphone packet 100 ms late.
export class MicrophoneWindow {
  private from: number
  private end = Infinity
  private through = -Infinity
  private timer?: NodeJS.Timeout
  private resolve!: () => void
  readonly done = new Promise<void>((resolve) => (this.resolve = resolve))
  private closed = false

  constructor(
    private readonly start: number,
    private readonly receive: (at: number, bytes: Buffer) => void,
  ) {
    this.from = start
  }

  resume(elapsed: number) {
    // Audio queued by the device during a pause can arrive after resume.
    this.from = this.start + elapsed
  }

  push(at: number, bytes: Buffer) {
    if (this.closed) return
    const first = Math.max(0, Math.round((this.from - at) * 16))
    const last = Math.min(bytes.length / 2, Math.round((this.end - at) * 16))
    if (last > first)
      this.receive(Math.max(0, at + first / 16 - this.start), bytes.subarray(first * 2, last * 2))
    this.through = Math.max(this.through, at + bytes.length / 32)
    if (this.through >= this.end) this.close()
  }

  stop(elapsed: number) {
    if (this.closed || this.timer) return
    this.end = this.start + elapsed
    if (this.through >= this.end) return this.close()
    // A disconnected or silent microphone must never leave the overlay open.
    this.timer = setTimeout(() => this.close(), 180)
  }

  close() {
    if (this.closed) return
    this.closed = true
    clearTimeout(this.timer)
    this.resolve()
  }
}
