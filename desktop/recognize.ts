import { transcribe } from '../speech'
import { SpeechActivity } from '../speech/runtime'
import { samplesFromPCM, type Region } from '../speech/activity'
import { SAMPLE_RATE } from '../speech/types'
import type { Entry, Channel, Segment, Settings, Track } from './domain'
import { renderAudio } from './media'
import type { Vault } from './vault'

const samplesPerMs = SAMPLE_RATE / 1000
const step = SAMPLE_RATE * 84
const context = SAMPLE_RATE * 2
const speakerContext = Math.round(SAMPLE_RATE * 0.34)
const maxSpeechCore = SAMPLE_RATE * 24
const zero = Buffer.alloc((step + 2 * context) * 2)

type TrackWindow = { track: Track; first: number; end: number }

function audioReader(vault: Vault, entry: Entry, channel: Channel, signal?: AbortSignal) {
  const tracks: TrackWindow[] = entry.tracks
    .filter((track) => track.channel === channel)
    .map((track) => {
      const first = Math.round(track.start * samplesPerMs)
      return { track, first, end: first + track.samples }
    })
    .sort((a, b) => a.first - b.first)
  let cursor = 0,
    active: TrackWindow[] = []
  return async (first: number, end: number) => {
    signal?.throwIfAborted()
    active = active.filter((track) => track.end > first)
    while (cursor < tracks.length && tracks[cursor].first < end) {
      const track = tracks[cursor++]
      if (track.end > first) active.push(track)
    }
    return active.length
      ? renderAudio(
          vault,
          { ...entry, tracks: active.filter((track) => track.first < end).map(({ track }) => track) },
          first,
          end,
          channel,
          signal,
        )
      : zero.subarray(0, (end - first) * 2)
  }
}

function quietCut(samples: Float32Array, target: number) {
  const frame = Math.round(SAMPLE_RATE * 0.04)
  let best = target,
    energy = Infinity
  for (let at = target - frame; at >= Math.max(0, target - SAMPLE_RATE); at -= frame) {
    let amount = 0
    for (let i = at; i < at + frame; i++) amount += samples[i] ** 2
    if (amount < energy) {
      best = at + frame / 2
      energy = amount
    }
  }
  return best
}

// Prefer a gap near the core boundary. Keep lookahead on either side of the
// chosen cut so adjacent windows can still decode words that cross it.
function boundary(voice: Region[], first: number, target: number, end: number, samples: Float32Array) {
  if (target === end) return end
  const earliest = target - 3 * SAMPLE_RATE
  const latest = Math.min(end, target + SAMPLE_RATE)
  let previous = first,
    best: number | undefined
  for (let i = 0; i <= voice.length; i++) {
    const next = voice[i]?.first ?? end
    const from = Math.max(earliest, previous)
    const to = Math.min(latest, next)
    if (to > from) {
      const cut = Math.max(from, Math.min(to, target))
      if (best === undefined || Math.abs(cut - target) < Math.abs(best - target)) best = cut
    }
    previous = voice[i]?.end ?? end
  }
  return best ?? first + quietCut(samples, target - first)
}

function shortSpeech(regions: Region[], samples: Float32Array, origin: number): Region[] {
  const output: Region[] = []
  for (const region of regions) {
    let first = region.first
    while (region.end - first > maxSpeechCore) {
      const end = origin + quietCut(samples, first + maxSpeechCore - origin)
      output.push({ ...region, first, end })
      first = end
    }
    output.push({ ...region, first })
  }
  return output
}

// Dictation models can return one string for the entire input. Use disjoint
// cuts near pauses instead of overlapping repeated words across chunks.
const phraseWindow = 21 * SAMPLE_RATE
type Prefix = { through: number; segments: Segment[] }
export class DictationDraft {
  private controller = new AbortController()
  private prefix: Prefix = { through: 0, segments: [] }
  private current?: Promise<void>
  private failed = false
  constructor(
    private vault: Vault,
    private prefs: Settings,
    private dir: string,
  ) {}
  saved(item: Entry) {
    if (
      this.current ||
      this.failed ||
      item.kind !== 'dictation' ||
      item.duration * samplesPerMs < this.prefix.through + phraseWindow + context
    )
      return
    // At most one background read, with no pending audio queue. A missed window
    // is picked up on the next save or when recording stops.
    this.current = recognizeAudio(
      this.vault,
      item,
      this.prefs,
      this.dir,
      undefined,
      this.prefix,
      true,
      this.controller.signal,
    )
      .then(
        () => {},
        () => {
          this.failed = true
        },
      )
      .finally(() => {
        this.current = undefined
      })
  }
  cancel() {
    this.controller.abort()
  }
  async finish(prefs: Settings) {
    await this.current
    if (
      prefs.dictation === this.prefs.dictation &&
      prefs.silence === this.prefs.silence &&
      prefs.language === this.prefs.language
    )
      return this.prefix
  }
}

export async function recognize(
  vault: Vault,
  e: Entry,
  p: Settings,
  dir: string,
  progress?: (value: number) => void,
  prefix?: Prefix,
  signal?: AbortSignal,
) {
  return recognizeAudio(vault, e, p, dir, progress, prefix, false, signal)
}

async function recognizeAudio(
  vault: Vault,
  e: Entry,
  p: Settings,
  dir: string,
  progress: ((value: number) => void) | undefined,
  prefix: Prefix | undefined,
  preparing: boolean,
  signal?: AbortSignal,
) {
  signal?.throwIfAborted()
  const model = e.kind === 'dictation' ? p.dictation : p.meeting
  const length = Math.round(e.duration * samplesPerMs)
  const channels = [...new Set(e.tracks.map((track) => track.channel))]
  const total = length * channels.length
  const dictating = e.kind === 'dictation' && channels.length === 1 && channels[0] === 'mic'
  const checkpoint = dictating ? prefix : undefined
  const segments: Segment[] = checkpoint?.segments.slice() ?? []
  let completed = checkpoint?.through ?? 0
  progress?.(total > 0 ? completed / total : 0)
  signal?.throwIfAborted()
  if (total <= 0) {
    progress?.(1)
    signal?.throwIfAborted()
    return segments
  }

  const activity = new SpeechActivity()
  try {
    // Use diarization for turn boundaries, never as meeting-wide identities.
    await activity.open(dir, p.silence, p.separate && channels.includes('system'), signal)
    signal?.throwIfAborted()
    for (const channel of channels) {
      const read = audioReader(vault, e, channel, signal)
      let coreFirst = checkpoint?.through ?? 0
      while (coreFirst < length) {
        const first = Math.max(0, coreFirst - context)
        const span = dictating ? phraseWindow : step
        if (preparing && length - coreFirst < span + context) break
        const target = Math.min(length, coreFirst + span)
        const end = Math.min(length, target + context)
        const pcm = await read(first, end)
        signal?.throwIfAborted()
        const silent = pcm.equals(zero.subarray(0, pcm.length))
        const samples = silent ? new Float32Array(0) : samplesFromPCM(pcm)
        const voice = silent ? [] : await activity.detect(samples, first, signal)
        signal?.throwIfAborted()
        const coreEnd = voice.length ? boundary(voice, first, target, end, samples) : target
        const attributed =
          channel === 'system' ? await activity.separate(samples, first, voice, coreEnd, signal) : voice
        signal?.throwIfAborted()
        const regions = dictating ? attributed : shortSpeech(attributed, samples, first)

        let previousRegion: Region | undefined
        for (let i = 0; i < regions.length; i++) {
          const region = regions[i]
          const ownedStart = Math.max(coreFirst, region.first)
          const ownedEnd = Math.min(coreEnd, region.end)
          if (ownedEnd <= ownedStart) continue

          const joinsPrevious = i > 0 && regions[i - 1].end === region.first
          const joinsNext = i + 1 < regions.length && regions[i + 1].first === region.end
          const before = ownedStart === coreFirst ? context : joinsPrevious ? speakerContext : 0
          const after = ownedEnd === coreEnd ? context : joinsNext ? speakerContext : 0
          const firstSample = dictating
            ? ownedStart
            : Math.max(first, ownedStart - before, region.first - (joinsPrevious ? speakerContext : 0))
          const lastSample = dictating
            ? ownedEnd
            : Math.min(end, ownedEnd + after, region.end + (joinsNext ? speakerContext : 0))
          const input = pcm.subarray((firstSample - first) * 2, (lastSample - first) * 2)
          if (input.equals(zero.subarray(0, input.length))) continue
          const result = await transcribe({
            model,
            meeting: e.kind !== 'dictation',
            pcm: input,
            dir,
            language: p.language,
            signal,
            cloudModel: p.cloudModel,
            apiKey: model === 'openai' ? p.keys.openai : undefined,
          })
          signal?.throwIfAborted()
          progress?.((completed + ownedEnd - coreFirst) / total)
          let firstInTurn = true
          for (const segment of result) {
            const start = segment.start + firstSample / samplesPerMs
            const end = segment.end + firstSample / samplesPerMs
            const midpoint = ((start + end) / 2) * samplesPerMs
            if (midpoint < ownedStart || midpoint >= ownedEnd) continue
            segments.push({
              text: segment.text,
              start,
              end,
              channel,
              ...(firstInTurn &&
              region.speaker !== undefined &&
              (previousRegion ? previousRegion.speaker !== region.speaker : !region.continuesPrevious)
                ? { turnStart: true }
                : {}),
            })
            firstInTurn = false
          }
          if (!firstInTurn) previousRegion = region
        }
        signal?.throwIfAborted()
        completed += coreEnd - coreFirst
        coreFirst = coreEnd
        if (preparing && checkpoint) {
          checkpoint.segments = segments.slice()
          checkpoint.through = coreEnd
        }
        progress?.(completed / total)
      }
    }
  } finally {
    activity.close()
  }
  signal?.throwIfAborted()
  return segments
}
