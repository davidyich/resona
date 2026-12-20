import type { DiarizeSession, TranscribeModel, VadSession } from 'transcribe-cpp'
import { resolveModel } from './models'
import { SAMPLE_RATE } from './types'
import { accelerator } from './backend'

export type Region = { first: number; end: number; speaker?: number; continuesPrevious?: boolean }
type Turn = Region & { speaker: number }
const samplesPerMs = SAMPLE_RATE / 1000

export function samplesFromPCM(pcm: Buffer) {
  const view = new DataView(pcm.buffer, pcm.byteOffset, pcm.length)
  const samples = new Float32Array(pcm.length / 2)
  for (let i = 0; i < samples.length; i++) samples[i] = view.getInt16(i * 2, true) / 32768
  return samples
}

function overlap(left: Region, right: Region) {
  return Math.max(0, Math.min(left.end, right.end) - Math.max(left.first, right.first))
}

export function partition(voice: Region[], turns: Turn[]): Region[] {
  const speakers = new Map<number, { turns: Turn[]; cursor: number }>()
  for (const turn of turns) {
    let speaker = speakers.get(turn.speaker)
    if (!speaker) speakers.set(turn.speaker, (speaker = { turns: [], cursor: 0 }))
    speaker.turns.push(turn)
  }
  for (const speaker of speakers.values()) speaker.turns.sort((a, b) => a.first - b.first)
  return voice.flatMap((region) => {
    const candidates: Turn[] = []
    const covered = new Map<number, number>()
    for (const speaker of speakers.values()) {
      while (speaker.cursor < speaker.turns.length && speaker.turns[speaker.cursor].end <= region.first)
        speaker.cursor++
      for (
        let i = speaker.cursor;
        i < speaker.turns.length && speaker.turns[i].first < region.end;
        i++
      ) {
        const turn = speaker.turns[i]
        const shared = overlap(turn, region)
        if (!shared) continue
        candidates.push(turn)
        covered.set(turn.speaker, (covered.get(turn.speaker) ?? 0) + shared)
      }
    }
    if (!candidates.length) return [region]
    candidates.sort((a, b) => a.first - b.first)
    const output: Region[] = []
    let cursor = region.first,
      previous = candidates[0]
    for (let i = 1; i < candidates.length; i++) {
      const turn = candidates[i]
      const middle = Math.round((previous.end + turn.first) / 2)
      if (turn.speaker === previous.speaker) {
        if (turn.end > previous.end) previous = turn
      } else if (
        previous.end <= turn.first + 2400 &&
        middle - cursor > 5600 &&
        region.end - middle > 5600
      ) {
        output.push({ first: cursor, end: middle, speaker: previous.speaker })
        cursor = middle
        previous = turn
      }
    }
    if (!output.length) {
      let best = previous.speaker
      for (const [speaker, duration] of covered) if (duration > covered.get(best)!) best = speaker
      return [{ ...region, speaker: best }]
    }
    output.push({ first: cursor, end: region.end, speaker: previous.speaker })
    return output
  })
}

// Native slot numbers are local to each run. Match only speakers who share real
// observed speech in the overlap, assigning a new identity when the evidence is absent.
function identify(earlier: Turn[], later: Turn[], allocate: () => number): Turn[] {
  function grouped(turns: Turn[]) {
    const groups = new Map<number, Turn[]>()
    for (const turn of turns) {
      const group = groups.get(turn.speaker)
      if (group) group.push(turn)
      else groups.set(turn.speaker, [turn])
    }
    for (const group of groups.values()) group.sort((a, b) => a.first - b.first)
    return groups
  }
  const pairs: { local: number; speaker: number; shared: number }[] = []
  const before = grouped(earlier)
  const after = grouped(later)
  for (const [speaker, left] of before) {
    for (const [local, right] of after) {
      let i = 0,
        j = 0,
        shared = 0
      while (i < left.length && j < right.length) {
        shared += overlap(left[i], right[j])
        if (left[i].end < right[j].end) i++
        else j++
      }
      if (shared) pairs.push({ local, speaker, shared })
    }
  }
  pairs.sort((a, b) => b.shared - a.shared)
  const map = new Map<number, number>(),
    used = new Set<number>()
  for (const { local, speaker, shared } of pairs) {
    if (shared < 1600 || map.has(local) || used.has(speaker)) continue
    map.set(local, speaker)
    used.add(speaker)
  }
  return later.map((turn) => {
    if (!map.has(turn.speaker)) map.set(turn.speaker, allocate())
    return { ...turn, speaker: map.get(turn.speaker)! }
  })
}

export class Activity {
  private vadDir?: string
  private previous?: { turns: Turn[]; boundary: number }
  private vadModel?: TranscribeModel
  private vad?: VadSession
  private diarModel?: TranscribeModel
  private diar?: DiarizeSession
  private diarPath?: string
  private diarGpu = false
  private diarBackend: 'cuda' | 'vulkan' = 'vulkan'
  get separationBackend() {
    return this.diarGpu ? (this.diarBackend === 'cuda' ? 'CUDA' : 'Vulkan') : 'CPU'
  }
  private inputTooLong?: typeof import('transcribe-cpp').InputTooLong

  async open(dir: string, silence: boolean, separate: boolean, backend: 'cuda' | 'vulkan' = 'vulkan') {
    this.close()
    this.diarBackend = backend
    if (!silence && !separate) return
    const { TranscribeModel, InputTooLong } = await import('transcribe-cpp')
    this.inputTooLong = InputTooLong
    const vadPath = silence && (await resolveModel(dir, 'silero'))
    if (vadPath) {
      this.vadModel = await TranscribeModel.load(vadPath, { backend: 'cpu' })
      this.vad = this.vadModel.createVadSession({ nThreads: 1 })
      this.vadDir = dir
    }
    const path = separate && (await resolveModel(dir, 'sortformer'))
    if (path) {
      this.diarPath = path
      await this.openDiarizer(
        path,
        process.platform === 'win32' && process.env.RESONA_DIARIZATION_BACKEND !== 'cpu',
      )
    }
  }

  private async openDiarizer(path: string, accelerated: boolean): Promise<void> {
    this.diar?.dispose()
    this.diarModel?.dispose()
    this.diar = undefined
    this.diarModel = undefined
    this.diarGpu = false
    const { TranscribeModel, getAvailableBackendsAsync } = await import('transcribe-cpp')
    try {
      const device = accelerated
        ? accelerator(await getAvailableBackendsAsync(), this.diarBackend)
        : undefined
      if (accelerated && this.diarBackend === 'cuda' && !device) throw Error('CUDA unavailable')
      this.diarModel = await TranscribeModel.load(path, device ? { device } : { backend: 'cpu' })
      if (accelerated && this.diarBackend === 'cuda' && this.diarModel.device.deviceType === 'cpu')
        throw Error('CUDA unavailable')
      this.diar = this.diarModel.createDiarizeSession({ nThreads: 4 })
      this.diarGpu = !!device && this.diarModel.device.deviceType !== 'cpu'
    } catch (error) {
      if (!accelerated || this.diarBackend === 'cuda') throw error
      await this.openDiarizer(path, false)
    }
  }

  async detectLocalSpeech(dir: string, samples: Float32Array, offset: number) {
    // Missing weights are not cached: a download may complete between phrases.
    if (this.vadDir !== dir || this.diar) await this.open(dir, true, false)
    return this.detect(samples, offset)
  }

  async detect(samples: Float32Array, offset: number): Promise<Region[]> {
    if (!this.vad) return [{ first: offset, end: offset + samples.length }]
    const { segments } = await this.vad.run(samples, {
      threshold: 0.42,
      minSpeechMs: 140,
      minSilenceMs: 580,
      speechPadMs: 240,
    })
    return segments.map((segment) => ({
      first: offset + segment.startSample,
      end: offset + Math.min(segment.endSample, samples.length),
    }))
  }

  async separate(
    samples: Float32Array,
    offset: number,
    voice: Region[],
    boundary: number,
  ): Promise<Region[]> {
    if (!this.diar) return voice
    if (!voice.length) {
      this.previous = undefined
      return voice
    }
    const pad = SAMPLE_RATE / 2
    const first = Math.max(0, voice[0].first - offset - pad)
    const end = Math.min(samples.length, voice[voice.length - 1].end - offset + pad)
    const nativeTurns = await this.runTurns(samples.subarray(first, end), offset + first)
    const regions = partition(voice, nativeTurns)
    // Compare local labels only where both windows observed actual speech.
    // Keep a single bounded window; these numbers never become meeting identities.
    const turns = nativeTurns.flatMap((turn) =>
      voice.flatMap((region) => {
        const first = Math.max(turn.first, region.first)
        const end = Math.min(turn.end, region.end)
        return end > first ? [{ first, end, speaker: turn.speaker }] : []
      }),
    )
    const previous = this.previous
    if (previous && offset < previous.boundary && boundary > previous.boundary) {
      const last = previous.turns
        .filter((turn) => turn.first < previous.boundary)
        .sort((a, b) => b.end - a.end)[0]
      if (last) {
        const evidence = new Map<number, number>()
        for (const turn of turns)
          for (const before of previous.turns) {
            if (before.speaker !== last.speaker) continue
            const shared = overlap(turn, { ...before, end: Math.min(before.end, previous.boundary) })
            evidence.set(turn.speaker, (evidence.get(turn.speaker) ?? 0) + shared)
          }
        const ranked = [...evidence].sort((a, b) => b[1] - a[1])
        const best = ranked[0]
        if (best && best[1] >= 1600 && (!ranked[1] || best[1] > ranked[1][1] * 2)) {
          // Reject a slot that also covers another previous voice in the overlap.
          let other = 0
          for (const turn of turns)
            if (turn.speaker === best[0]) {
              for (const before of previous.turns)
                if (before.speaker !== last.speaker) {
                  other += overlap(turn, { ...before, end: Math.min(before.end, previous.boundary) })
                }
            }
          const first = regions.find((region) => region.end > previous.boundary)
          if (
            first &&
            first.speaker === best[0] &&
            best[1] > other * 2 &&
            first.first - Math.min(last.end, previous.boundary) <= SAMPLE_RATE * 1.5
          ) {
            first.continuesPrevious = true
          }
        }
      }
    }
    this.previous = turns.length ? { turns, boundary } : undefined
    return regions
  }

  // Streaming feed/flush returns the complete history and has an internal length
  // ceiling. Offline runs retain only a bounded window. If a native release
  // imposes a shorter limit, retry on joined subwindows instead of dropping audio.
  private async runTurns(samples: Float32Array, offset: number): Promise<Turn[]> {
    try {
      return (await this.diar!.run(samples)).flatMap((turn) => {
        const first = Math.min(samples.length, Math.max(0, Math.round(turn.t0Ms * samplesPerMs)))
        const end = Math.min(samples.length, Math.max(0, Math.round(turn.t1Ms * samplesPerMs)))
        return end > first
          ? [{ first: offset + first, end: offset + end, speaker: turn.speakerId }]
          : []
      })
    } catch (error) {
      if (!this.inputTooLong || !(error instanceof this.inputTooLong)) {
        // A driver can fail after loading successfully. Replay the same audio
        // on CPU, and keep that lane for the rest of this recording.
        if (!this.diarGpu || !this.diarPath) throw error
        await this.openDiarizer(this.diarPath, false)
        return this.runTurns(samples, offset)
      }
      if (samples.length <= 4 * SAMPLE_RATE) return []
      const middle = Math.floor(samples.length / 2)
      const context = Math.min(SAMPLE_RATE, Math.floor(samples.length / 8))
      const left = await this.runTurns(samples.subarray(0, middle + context), offset)
      const right = await this.runTurns(samples.subarray(middle - context), offset + middle - context)
      const tail = left.filter((turn) => turn.end > offset + middle - context)
      let next = left.reduce((id, turn) => Math.max(id, turn.speaker + 1), 1)
      const joined = identify(tail, right, () => next++)
      const boundary = offset + middle
      return [
        ...left
          .filter((turn) => turn.first < boundary)
          .map((turn) => ({ ...turn, end: Math.min(turn.end, boundary) })),
        ...joined
          .filter((turn) => turn.end > boundary)
          .map((turn) => ({ ...turn, first: Math.max(turn.first, boundary) })),
      ]
    }
  }

  close() {
    this.vadDir = undefined
    this.diar?.dispose()
    this.diarModel?.dispose()
    this.vad?.dispose()
    this.vadModel?.dispose()
    this.diar = undefined
    this.diarModel = undefined
    this.diarPath = undefined
    this.diarGpu = false
    this.vad = undefined
    this.vadModel = undefined
    this.previous = undefined
    this.inputTooLong = undefined
  }
}
