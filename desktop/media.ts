import { SilenceReminder } from './silence'
import { t } from './i18n'
import { spawn } from 'node:child_process'
import { MicrophoneWindow } from './microphone-window'
import { addAbortListener } from 'node:events'
import { CaptureInputs, type CaptureInput } from './capture-inputs'
import type { Vault } from './vault'
import type { Channel, Entry, Track, CaptureState } from './domain'
import { encode, decode, mix, peak } from './audio'
export { encode } from './audio'
import { join } from 'node:path'

const bin =
  process.versions.electron && !process.defaultApp
    ? join(process.resourcesPath, 'bin')
    : join(process.cwd(), 'native', 'bin')
const binary = join(bin, process.platform === 'win32' ? 'ffmpeg.exe' : 'ffmpeg')
const pcm = ['-f', 's16le', '-ar', '16000', '-ac', '1']
const block = 16000 * 30
const maxPendingTracks = 8
function decodeFailure(log: string, code: number | null) {
  if (/matches no streams|does not contain any stream/i.test(log))
    return t('В файле нет звуковой дорожки.', 'This file has no audio track.')
  if (/permission denied|operation not permitted|no such file/i.test(log))
    return t(
      'Нет доступа к файлу. Проверьте права на чтение.',
      'Cannot open the file. Check read permissions.',
    )
  if (/decoder .*not found|unknown decoder|unsupported codec|not implemented/i.test(log))
    return t(
      'Аудиокодек не поддерживается. Экспортируйте запись в WAV или FLAC.',
      'Unsupported audio codec. Export the recording as WAV or FLAC.',
    )
  if (/ebml header|invalid data found|moov atom not found/i.test(log))
    return t(
      'Повреждён заголовок файла. Выберите полную запись с начала.',
      'The file header is invalid. Choose the full recording from the beginning.',
    )
  return t('Не удалось прочитать аудио', 'Could not decode audio') + ' (FFmpeg ' + (code ?? '–') + ')'
}

export async function* importAudio(path: string, signal?: AbortSignal, recovered?: () => void) {
  signal?.throwIfAborted()
  const child = spawn(
    binary,
    [
      '-nostdin',
      '-v',
      'error',
      // Browser recordings can end without a duration or index. Decode to EOF,
      // allowing FFmpeg to resync after a bad packet instead of failing the file.
      '-fflags',
      '+discardcorrupt+genpts',
      '-protocol_whitelist',
      'file,pipe',
      '-i',
      path,
      '-map',
      '0:a:0',
      '-vn',
      '-af',
      'asetpts=N/SR/TB',
      ...pcm,
      'pipe:1',
    ],
    { windowsHide: true },
  )
  let spawnError: NodeJS.ErrnoException | undefined
  let diagnostics = ''
  let damaged = false
  child.stderr.setEncoding('utf8')
  child.stderr.on('data', (data: string) => {
    // Keep diagnostics bounded and never send local paths or media metadata to the UI.
    diagnostics = (diagnostics + data).slice(-4096)
    if (
      /error (parsing|decoding|submitting)|invalid .*packet|corrupt|file ended prematurely|truncating packet/i.test(
        diagnostics,
      )
    )
      damaged = true
  })
  const done = new Promise<number | null>((resolve) => {
    child.once('close', resolve)
    child.on('error', (error) => {
      spawnError = error
    })
  })
  const stop = () => {
    if (child.exitCode === null && child.signalCode === null && !child.killed) child.kill('SIGKILL')
  }
  const abort = signal && addAbortListener(signal, stop)
  let timedOut = false
  const idle = setTimeout(() => {
    timedOut = true
    stop()
  }, 120_000).unref()
  child.once('close', () => abort?.[Symbol.dispose]())
  let size = 0
  try {
    let tail: Buffer | undefined
    for await (const buf of child.stdout) {
      signal?.throwIfAborted()
      idle.refresh()
      size += buf.length
      // Pipe boundaries can split a 16-bit sample, particularly on Windows.
      const chunk = tail ? Buffer.concat([tail, buf]) : (buf as Buffer)
      const end = chunk.length - (chunk.length % 2)
      tail = end === chunk.length ? undefined : chunk.subarray(end)
      if (end) yield chunk.subarray(0, end)
    }
    signal?.throwIfAborted()
    if (tail) throw Error('Файл завершился на неполном аудиосэмпле')
    const code = await done
    signal?.throwIfAborted()
    if (spawnError)
      throw Error(
        t('Не удалось запустить FFmpeg', 'Could not start FFmpeg') +
          ' (' +
          (spawnError.code ?? code) +
          ')',
      )
    if (timedOut)
      throw Error(
        t(
          'Декодер не отвечает. Повторите импорт.',
          'The decoder stopped responding. Retry the import.',
        ),
      )
    if (!size || (code !== 0 && (!damaged || code === null)))
      throw Error(decodeFailure(diagnostics, code))
    if (damaged) recovered?.()
  } finally {
    clearTimeout(idle)
    stop()
    await done
    signal?.throwIfAborted()
  }
}

// Timestamps on both input devices share a clock. Preserve silence instead of concatenating
// late packets, and avoid repeatedly padding tiny discrepancies from resampling.
export class Timeline {
  private buffers = new Map<Channel, { start: number; bytes: Buffer; used: number }>()
  private serial = { mic: 0, system: 0 }
  duration = 0
  constructor(private save: (track: Track, bytes: Buffer) => void) {}
  private flush(channel: Channel) {
    const slot = this.buffers.get(channel)
    if (!slot?.used) return
    const name = channel + '-' + String(this.serial[channel]++).padStart(6, '0') + '.flac'
    this.buffers.delete(channel)
    this.save(
      { channel, name, start: slot.start / 16, samples: slot.used },
      slot.bytes.subarray(0, slot.used * 2),
    )
  }
  add(channel: Channel, at: number, data: Buffer) {
    let sample = Math.max(0, Math.round(at * 16))
    const prev = this.buffers.get(channel)
    if (prev) {
      const diff = sample - (prev.start + prev.used)
      if (Math.abs(diff) < 160) sample -= diff
      else if (diff > 0) this.flush(channel)
      else {
        data = data.subarray(-diff * 2)
        sample -= diff
      }
    }
    while (data.length >= 2) {
      let slot = this.buffers.get(channel)
      if (!slot) {
        slot = { start: sample, bytes: Buffer.allocUnsafe(block * 2), used: 0 }
        this.buffers.set(channel, slot)
      }
      const count = Math.min(block - slot.used, data.length >> 1)
      data.copy(slot.bytes, slot.used * 2, 0, count * 2)
      sample += count
      slot.used += count
      data = data.subarray(count * 2)
      if (slot.used === block) this.flush(channel)
    }
    this.duration = Math.max(this.duration, sample / 16)
  }
  finish() {
    this.flush('mic')
    this.flush('system')
  }
}
export class Recorder {
  readonly timeline: Timeline
  readonly state: CaptureState
  private inputs?: CaptureInputs
  private resumedAt = 0
  private window?: MicrophoneWindow
  private attached?: Recorder
  private flushing = Promise.resolve()
  private pendingTracks = 0
  private overloaded = false
  private saveFailed = false
  private pausedAt = 0
  private removed = 0
  private start = 0
  private error = ''
  private quiet = new SilenceReminder()
  private stopping = false
  private discarded = false
  private log: NodeJS.Timeout
  readonly done: Promise<void>
  constructor(
    source: string | Recorder,
    private vault: Vault,
    item: Entry,
    pid: number | number[],
    mic: boolean,
    onTick: (state: CaptureState) => void,
    onQuiet: () => void,
    onSaved?: (item: Entry) => void,
  ) {
    if (typeof source !== 'string' && (!source.canDictate || item.kind !== 'dictation'))
      throw Error('Microphone stream unavailable')
    this.state = {
      entryId: item.id,
      kind: item.kind,
      paused: false,
      handsFree: false,
      elapsed: 0,
      mic: 0,
      system: 0,
      starting: true,
      hasMic: item.kind !== 'meeting' || mic,
    }
    this.timeline = new Timeline((track, bytes) => {
      if (this.overloaded || this.saveFailed || this.discarded) return
      // Blocking the pipe would move the backlog into the native capture helper.
      if (this.pendingTracks >= maxPendingTracks) {
        this.overloaded = true
        this.error = 'Не удалось сохранить звук с нужной скоростью. Запись остановлена.'
        this.stop()
        return
      }
      this.pendingTracks++
      this.flushing = this.flushing.then(async () => {
        try {
          if (!this.saveFailed && !this.discarded) {
            await saveTrack(this.vault, item.id, track, bytes)
            if (!this.stopping) onSaved?.(this.vault.get(item.id))
          }
        } catch (err) {
          this.saveFailed = true
          this.error = err instanceof Error ? err.message : String(err)
          this.stop()
        } finally {
          this.pendingTracks--
        }
      })
    })
    this.log = setInterval(() => {
      if (this.start)
        this.state.elapsed = Math.max(
          0,
          (this.pausedAt || performance.now()) - this.start - this.removed,
        )
      const minutes = vault.prefs.quietMinutes
      if (
        item.kind === 'meeting' &&
        this.start &&
        !this.state.paused &&
        !this.stopping &&
        this.quiet.due(this.state.elapsed, minutes)
      ) {
        this.state.quiet = minutes
        onQuiet()
      }
      onTick(this.state)
      this.state.mic *= 0.55
      this.state.system *= 0.55
    }, 100)
    const ended =
      typeof source === 'string'
        ? this.openDevice(source, item, pid, mic)
        : this.followMicrophone(source)
    this.done = ended.then(async () => {
      clearInterval(this.log)
      const endedAt = Date.now()
      const stopped = this.stopping || !!this.window
      this.stopping = true
      // End the secondary stream even when the device closes unexpectedly.
      // Its save failure must never invalidate a successful meeting recording.
      const attached = this.attached
      attached?.window?.close()
      if (attached) await attached.done.catch(() => {})
      await this.flushing
      if (this.discarded) return
      this.timeline.finish()
      await this.flushing
      if (this.discarded) return
      vault.update(item.id, { endedAt })
      if (this.error || !stopped || !vault.get(item.id).tracks.length)
        throw Error(this.error || 'Источник не передал звук или запись прервалась')
      const channels = new Set(vault.get(item.id).tracks.map((t) => t.channel))
      if (
        item.kind === 'meeting' &&
        (!channels.has('system') || (this.state.hasMic && !channels.has('mic')))
      )
        throw Error('Получены не все дорожки. Доступный звук сохранён.')
    })
  }
  get canDictate() {
    return (
      this.state.kind !== 'dictation' &&
      this.state.hasMic &&
      !this.state.starting &&
      !this.state.paused &&
      !this.stopping &&
      !this.inputs?.switching &&
      !this.attached
    )
  }
  private followMicrophone(source: Recorder) {
    const now = performance.now()
    this.start = now
    this.state.starting = false
    const offset = now - source.start - source.removed
    this.window = new MicrophoneWindow(offset, (at, bytes) => this.audio('mic', at, bytes))
    source.attached = this
    return this.window.done.finally(() => {
      if (source.attached === this) source.attached = undefined
    })
  }
  private audio(channel: Channel, at: number, bytes: Buffer) {
    if (this.state.paused || !this.start || this.error || this.discarded) return
    try {
      // A paused device may have buffered a final packet before handover.
      if (at < this.resumedAt) {
        bytes = bytes.subarray(Math.round((this.resumedAt - at) * 16) * 2)
        if (!bytes.length) return
        at = this.resumedAt
      }
      const elapsed = at - this.removed
      this.timeline.add(channel, elapsed, bytes)
      const amplitude = peak(bytes)
      this.state[channel] = Math.max(this.state[channel], Math.min(1, amplitude / 15500))
      if (this.state.kind === 'meeting' && this.vault.prefs.quietMinutes)
        this.quiet.observe(this.state.elapsed, bytes, amplitude)
      if (channel === 'mic') this.attached?.window?.push(elapsed, bytes)
    } catch {
      this.error = 'Ошибка приёма звука'
      this.stop()
    }
  }
  private openDevice(source: string, item: Entry, pid: number | number[], mic: boolean) {
    const devices = (this.inputs = new CaptureInputs(
      source,
      item.kind === 'meeting',
      (hasMic) => {
        const now = performance.now()
        if (this.state.starting) this.start = now
        this.state.starting = false
        this.state.hasMic = hasMic
        this.state.mic = this.state.system = 0
        return now - this.start
      },
      (channel, at, bytes) => this.audio(channel, at, bytes),
      (message) => {
        this.error = message
        this.stop()
      },
    ))
    void devices
      .open({ pid, mic: item.kind !== 'meeting' || mic, micId: this.vault.prefs.micId })
      .catch((error) => {
        if (!this.stopping) {
          this.error = error.message
          this.stop()
        }
      })
    return devices.done
  }
  async switchInput(next: CaptureInput) {
    if (!this.inputs || this.state.starting || this.stopping || this.state.kind === 'dictation')
      throw Error(t('Запись недоступна.', 'Recording unavailable.'))
    if (!next.mic && (this.attached || this.state.kind === 'note'))
      throw Error(
        t(
          'Для диктовки и голосовой заметки нужен микрофон.',
          'Voice notes and dictation need a microphone.',
        ),
      )
    await this.inputs.open(next)
    this.keep()
  }
  keep() {
    this.state.quiet = undefined
    this.quiet.reset(this.state.elapsed)
  }
  pause() {
    if (!this.start || this.stopping) return
    this.keep()
    if (this.state.paused) {
      const now = performance.now()
      this.removed += now - this.pausedAt
      this.resumedAt = now - this.start
      this.window?.resume(now - this.start)
      this.pausedAt = 0
    } else {
      this.attached?.window?.close()
      this.pausedAt = performance.now()
    }
    this.state.paused = !this.state.paused
  }
  discard() {
    if (this.stopping || this.state.kind === 'dictation') return false
    this.discarded = true
    this.stop()
    return true
  }
  stop() {
    if (this.stopping) return
    this.stopping = true
    if (this.window) return this.window.stop(performance.now() - this.start)
    this.attached?.stop()
    this.inputs?.stop()
  }
}
async function saveTrack(vault: Vault, id: string, track: Track, bytes: Buffer, signal?: AbortSignal) {
  signal?.throwIfAborted()
  const data = await encode(bytes)
  signal?.throwIfAborted()
  const e = vault.get(id)
  vault.audio(id, track.name, data)
  vault.update(id, {
    tracks: [...e.tracks, track],
    duration: Math.max(e.duration, track.start + track.samples / 16),
  })
}
export async function ingest(vault: Vault, id: string, path: string, signal?: AbortSignal) {
  const saved: { track: Track; data: Buffer }[] = []
  const timeline = new Timeline((track, data) => saved.push({ track, data }))
  const flush = async () => {
    for (const t of saved.splice(0)) await saveTrack(vault, id, t.track, t.data, signal)
  }
  let damaged = false
  for await (const chunk of importAudio(path, signal, () => {
    damaged = true
  })) {
    signal?.throwIfAborted()
    timeline.add('system', timeline.duration, chunk)
    await flush()
  }
  signal?.throwIfAborted()
  timeline.finish()
  await flush()
  if (damaged) vault.update(id, { incompleteAudio: true })
}
export async function renderAudio(
  vault: Vault,
  e: Entry,
  first: number,
  end: number,
  channel?: Channel,
  signal?: AbortSignal,
) {
  signal?.throwIfAborted()
  const out = Buffer.alloc((end - first) * 2)
  for (const t of e.tracks) {
    const from = Math.round(t.start * 16),
      to = from + t.samples
    if (from >= end || to <= first || (channel && channel !== t.channel)) continue
    const data = await decode(vault.audio(e.id, t.name), t.samples)
    signal?.throwIfAborted()
    if (data.length !== t.samples * 2) throw Error('Повреждён фрагмент звука')
    const left = Math.max(first, from),
      right = Math.min(end, to)
    mix(
      out.subarray((left - first) * 2, (right - first) * 2),
      data.subarray((left - from) * 2, (right - from) * 2),
    )
  }
  return out
}
function wav(size: number) {
  const header = Buffer.alloc(44)
  header.write('RIFF')
  header.writeUInt32LE(36 + size, 4)
  header.write('WAVEfmt ', 8)
  header.writeUInt32LE(16, 16)
  header.writeUInt16LE(1, 20)
  header.writeUInt16LE(1, 22)
  header.writeUInt32LE(16000, 24)
  header.writeUInt32LE(32000, 28)
  header.writeUInt16LE(2, 32)
  header.writeUInt16LE(16, 34)
  header.write('data', 36)
  header.writeUInt32LE(size, 40)
  return header
}
export function audioResponse(vault: Vault, req: Request) {
  const url = new URL(req.url)
  const e = vault.get(url.hostname)
  const channel = url.pathname === '/mic' ? 'mic' : url.pathname === '/system' ? 'system' : undefined
  const size = Math.round(e.duration * 16) * 2,
    total = size + 44
  const range = req.headers.get('range')?.match(/^bytes=(\d+)-(\d*)$/)
  const start = Number(range?.[1] || 0),
    last = Math.min(Number(range?.[2] || total - 1), total - 1)
  if (start > last)
    return new Response(null, { status: 416, headers: { 'Content-Range': 'bytes */' + total } })
  let cursor = start
  const canceled = new AbortController()
  const signal = AbortSignal.any([req.signal, canceled.signal])
  const stream = new ReadableStream<Uint8Array>(
    {
      async pull(controller) {
        if (signal.aborted) {
          controller.close()
          return
        }
        if (cursor < 44) {
          controller.enqueue(new Uint8Array(wav(size).subarray(cursor, Math.min(last + 1, 44))))
          cursor = 44
        } else {
          const first = Math.floor((cursor - 44) / 2)
          const end = Math.min(Math.ceil((last - 43) / 2), first + block)
          let data: Buffer
          try {
            data = await renderAudio(vault, e, first, end, channel, signal)
          } catch (err) {
            if (!signal.aborted) throw err
            if (!canceled.signal.aborted) controller.close()
            return
          }
          if (canceled.signal.aborted) return
          if (signal.aborted) {
            controller.close()
            return
          }
          const offset = (cursor - 44) % 2
          const count = Math.min(data.length - offset, last + 1 - cursor)
          controller.enqueue(new Uint8Array(data.buffer, data.byteOffset + offset, count))
          cursor += count
        }
        if (cursor > last) controller.close()
      },
      cancel() {
        canceled.abort()
      },
    },
    { highWaterMark: 0 },
  )
  return new Response(stream, {
    status: range ? 206 : 200,
    headers: {
      'Content-Type': 'audio/wav',
      'Cache-Control': 'no-store',
      'Accept-Ranges': 'bytes',
      'Content-Length': String(last - start + 1),
      ...(range ? { 'Content-Range': 'bytes ' + start + '-' + last + '/' + total } : {}),
    },
  })
}
