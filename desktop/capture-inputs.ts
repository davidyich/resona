import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process'
import { createInterface } from 'node:readline'
import type { Channel } from './domain'
import { t } from './i18n'

type Packet = { channel: Channel; at: number; bytes: Buffer }
type Stream = {
  child: ChildProcessWithoutNullStreams
  offset: number
  stopTimer?: NodeJS.Timeout
}
export type CaptureInput = { pid: number | number[]; mic: boolean; micId: string }

// Helpers timestamp their packets from zero. Keep the recording clock, encoder
// and dictation subscriber alive when changing devices or process filters.
export class CaptureInputs {
  private active?: Stream
  private opening?: { stream: Stream; cancel: (error: Error) => void }
  private tail?: { stream: Stream; until: number; queued: Packet[]; timer: NodeJS.Timeout }
  private ended = false
  private finish!: () => void
  readonly done = new Promise<void>((resolve) => {
    this.finish = resolve
  })

  constructor(
    private executable: string,
    private meeting: boolean,
    private ready: (mic: boolean) => number,
    private audio: (channel: Channel, at: number, bytes: Buffer) => void,
    private failed: (message: string) => void,
  ) {}

  private shutdown(stream: Stream) {
    const { child } = stream
    if (stream.stopTimer || child.exitCode !== null || child.signalCode !== null) return
    child.stdin.end('stop\n')
    stream.stopTimer = setTimeout(() => {
      if (child.exitCode === null && child.signalCode === null) child.kill()
    }, 4000).unref()
  }

  private flushTail() {
    if (!this.tail) return
    const { queued, timer } = this.tail
    clearTimeout(timer)
    this.tail = undefined
    for (const packet of queued) this.audio(packet.channel, packet.at, packet.bytes)
  }

  private receive(stream: Stream, packet: Packet) {
    const { channel, at, bytes } = packet
    if (this.tail?.stream === stream) {
      // A Windows multi-process mixer can release buffered samples after stop.
      // Keep only the portion preceding the handover, in chronological order.
      const count = Math.round((this.tail.until - at) * 16)
      if (count > 0) this.audio(channel, at, bytes.subarray(0, count * 2))
    } else if (stream === this.active) {
      if (this.tail) this.tail.queued.push(packet)
      else this.audio(channel, at, bytes)
    }
  }

  get switching() {
    return !!this.opening
  }

  async open({ pid, mic, micId }: CaptureInput) {
    if (this.ended || this.opening || this.tail)
      throw Error(t('Дождитесь переключения звука.', 'Wait for the audio source to switch.'))
    const child = spawn(
      this.executable,
      [
        'record',
        this.meeting ? (mic ? 'both' : 'system') : 'mic',
        String(pid),
        ...(mic && micId ? [micId] : []),
      ],
      { windowsHide: true },
    )
    const stream: Stream = { child, offset: 0 }
    child.stdin.on('error', () => {})
    child.stderr.resume()
    const reader = createInterface({ input: child.stdout })
    return new Promise<void>((resolve, reject) => {
      const timer = setTimeout(
        () => fail(t('Источник звука не отвечает.', 'Audio source did not respond.')),
        8000,
      ).unref()
      const cancel = (error: Error) => {
        clearTimeout(timer)
        this.opening = undefined
        this.shutdown(stream)
        reject(error)
      }
      this.opening = { stream, cancel }
      const fail = (message: string) => {
        if (this.opening?.stream === stream) cancel(new Error(message))
        else if (this.active === stream && !this.ended) this.failed(message)
      }
      reader.on('line', (line) => {
        try {
          const event = JSON.parse(line)
          if (event.type === 'error') fail(event.message)
          else if (event.type === 'ready' && this.opening?.stream === stream) {
            clearTimeout(timer)
            this.opening = undefined
            const previous = this.active
            stream.offset = this.ready(mic)
            this.active = stream
            if (previous) {
              this.tail = {
                stream: previous,
                until: stream.offset,
                queued: [],
                timer: setTimeout(() => {
                  this.flushTail()
                  if (!this.active && this.ended) this.finish()
                }, 250).unref(),
              }
              this.shutdown(previous)
            }
            resolve()
          } else if (event.type === 'audio') {
            this.receive(stream, {
              channel: event.channel,
              at: event.at + stream.offset,
              bytes: Buffer.from(event.data, 'base64'),
            })
          }
        } catch {
          fail(t('Ошибка приёма звука', 'Could not receive audio'))
        }
      })
      child.on('error', (error) => fail(error.message))
      child.once('close', () => {
        reader.close()
        if (this.opening?.stream === stream)
          fail(t('Не удалось подключить источник звука.', 'Could not open the audio source.'))
        clearTimeout(stream.stopTimer)
        if (this.tail?.stream === stream) this.flushTail()
        if (this.active === stream) {
          this.active = undefined
          this.stop()
        }
        if (!this.active && !this.tail && !this.opening) this.finish()
      })
    })
  }
  stop() {
    this.ended = true
    this.opening?.cancel(new Error(t('Запись завершена.', 'The recording has ended.')))
    if (this.active) this.shutdown(this.active)
    else if (!this.tail) this.finish()
  }
}
