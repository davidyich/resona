import { detectLocalSpeech, transcribeWindows, retainMeetingModel } from '../speech'
import { SpeechActivity } from '../speech/runtime'
import { samplesFromPCM, type Region } from '../speech/activity'
import { resolveModel } from '../speech/models'
import { backendForModel, type MeetingPerformance } from '../speech/backend'
import { cudaSupported, cudaInstalled } from '../speech/cuda-pack'
import { splitSpeakerTurn } from '../speech/gigaam-window'
import { meetingWindowBatch, SAMPLE_RATE, type TranscribeOptions } from '../speech/types'
import { dictationRegions } from '../speech/dictation-regions'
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

type LocalRun = Pick<TranscribeOptions, 'localPath' | 'onDevice'> & { stats?: MeetingPerformance }

export async function recognize(
  vault: Vault,
  e: Entry,
  p: Settings,
  dir: string,
  progress?: (value: number) => void,
  prefix?: Prefix,
  signal?: AbortSignal,
  local?: LocalRun,
) {
  return recognizeAudio(vault, e, p, dir, progress, prefix, false, signal, local)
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
  local?: LocalRun,
) {
  signal?.throwIfAborted()
  const model = e.kind === 'dictation' ? p.dictation : p.meeting
  const length = Math.round(e.duration * samplesPerMs)
  const channels = [...new Set(e.tracks.map((track) => track.channel))]
  let total = length * channels.length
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

  const releaseModel = model === 'gigaam4' && !dictating ? retainMeetingModel() : undefined
  const activity = new SpeechActivity()
  try {
    // Use diarization for turn boundaries, never as meeting-wide identities.
    // A missing optional diarizer must not start a second native process.
    const separate =
      e.kind !== 'dictation' &&
      p.separate &&
      channels.includes('system') &&
      !!(await resolveModel(dir, 'sortformer'))
    const accelerate = model === 'gigaam4' && !dictating
    const stats = accelerate && local?.stats
    const overlap = accelerate && length > step
    // Keep Windows neural recognition in its own process (including the CUDA
    // provider). A single lookahead window overlaps VAD/turn detection and FLAC
    // decoding with recognition without reading the full recording into memory.
    const localVad =
      p.silence &&
      !separate &&
      model !== 'openai' &&
      !(accelerate && (process.platform === 'win32' || overlap))
    // Preparation and recognition are separate work. The system channel
    // also runs speaker separation when enabled.
    const weight = (channel: Channel) => (separate && channel === 'system' ? 2 : 1)
    total = length * channels.reduce((sum, channel) => sum + weight(channel), 0)
    if (accelerate) local?.onDevice?.({ backend: '', device: '', gpu: false, stage: 'preparing' })
    const cudaSpeakers =
      separate &&
      overlap &&
      !['cpu', 'vulkan'].includes(process.env.RESONA_DIARIZATION_BACKEND ?? '') &&
      backendForModel(
        model,
        true,
        process.platform,
        process.env.RESONA_GIGAAM_BACKEND,
        cudaSupported(),
      ) === 'cuda' &&
      cudaInstalled(dir)
    if (!localVad) await activity.open(dir, p.silence, separate, signal, cudaSpeakers)
    signal?.throwIfAborted()
    const orderedChannels =
      separate && overlap ? [...channels].sort((a, b) => weight(a) - weight(b)) : channels
    const cursors = orderedChannels.map((channel) => ({
      channel,
      read: audioReader(vault, e, channel, signal),
      through: checkpoint?.through ?? 0,
    }))
    const span = dictating ? phraseWindow : step
    async function prepare(cursor: (typeof cursors)[number]) {
      const { channel, read, through: coreFirst } = cursor
      const first = Math.max(0, coreFirst - context)
      const target = Math.min(length, coreFirst + span)
      const end = Math.min(length, target + context)
      const pcm = await read(first, end)
      signal?.throwIfAborted()
      const silent = pcm.equals(zero.subarray(0, pcm.length))
      const samples = silent ? new Float32Array(0) : samplesFromPCM(pcm)
      const detectStart = performance.now()
      const voice = silent
        ? []
        : localVad
          ? await detectLocalSpeech(dir, samples, first, e.kind !== 'dictation', signal)
          : await activity.detect(samples, first, signal)
      if (stats && !silent && p.silence) stats.vadMs += performance.now() - detectStart
      signal?.throwIfAborted()
      const coreEnd = voice.length ? boundary(voice, first, target, end, samples) : target
      const diarize = separate && channel === 'system'
      const speakerStart = performance.now()
      const attributed = diarize
        ? await activity.separate(samples, first, voice, coreEnd, signal)
        : voice
      if (stats && diarize && voice.length) {
        stats.separationMs += performance.now() - speakerStart
        stats.separationBackend = activity.separationBackend
      }
      signal?.throwIfAborted()
      const regions = dictating
        ? dictationRegions(attributed, model)
        : shortSpeech(attributed, samples, first)
      cursor.through = coreEnd
      return { channel, coreFirst, first, end, pcm, regions, coreEnd }
    }

    function next() {
      const cursor = cursors.reduce((best, candidate) =>
        (overlap && candidate.through < best.through) || best.through >= length ? candidate : best,
      )
      if (cursor.through >= length || (preparing && length - cursor.through < span + context)) return
      return prepare(cursor)
    }

    let pending = next()
    while (pending) {
      const { channel, coreFirst, first, end, pcm, regions, coreEnd } = await pending
      signal?.throwIfAborted()
      pending = overlap ? next() : undefined
      // Only publish progress from the foreground window, even while the next
      // channel's preparation runs. It can fail after recognition is cancelled.
      pending?.catch(() => {})
      const windowWeight = weight(channel)
      const prepared = accelerate ? (windowWeight === 2 ? 0.6 : 0.15) : 0
      const work = (coreEnd - coreFirst) * windowWeight
      if (prepared) progress?.((completed + work * prepared) / total)

      const windows = []
      for (let i = 0; i < regions.length; i++) {
        const region = regions[i]
        const ownedStart = Math.max(coreFirst, region.first)
        if (Math.min(coreEnd, region.end) <= ownedStart) continue
        const joinsPrevious = i > 0 && regions[i - 1].end === region.first
        // A subsecond speaker turn plus padding often clips a syllable and
        // decodes the same speech twice. Keep both voices in one bounded input.
        const nextRegion = regions[i + 1]
        const second =
          overlap &&
          process.platform === 'win32' &&
          region.speaker !== undefined &&
          nextRegion?.speaker !== undefined &&
          region.speaker !== nextRegion.speaker &&
          region.end === nextRegion.first &&
          region.first >= coreFirst &&
          nextRegion.end <= coreEnd &&
          Math.min(region.end - region.first, nextRegion.end - nextRegion.first) < SAMPLE_RATE &&
          nextRegion.end - region.first <= maxSpeechCore
            ? nextRegion
            : undefined
        if (second) i++
        const lastRegion = second ?? region
        const ownedEnd = Math.min(coreEnd, lastRegion.end)
        const joinsNext = regions[i + 1]?.first === lastRegion.end
        const before = ownedStart === coreFirst ? context : joinsPrevious ? speakerContext : 0
        const after = ownedEnd === coreEnd ? context : joinsNext ? speakerContext : 0
        const firstSample = dictating
          ? ownedStart
          : Math.max(first, ownedStart - before, region.first - (joinsPrevious ? speakerContext : 0))
        const lastSample = dictating
          ? ownedEnd
          : Math.min(end, ownedEnd + after, lastRegion.end + (joinsNext ? speakerContext : 0))
        const input = pcm.subarray((firstSample - first) * 2, (lastSample - first) * 2)
        if (input.equals(zero.subarray(0, input.length))) continue
        windows.push({ input, region, second, ownedStart, ownedEnd, firstSample })
      }
      let previousRegion: Region | undefined
      const groupSize =
        overlap && e.kind !== 'dictation' && process.platform === 'win32' ? meetingWindowBatch : 1
      for (let index = 0; index < windows.length; index += groupSize) {
        const group = windows.slice(index, index + groupSize)
        const recognizeStart = performance.now()
        const results = await transcribeWindows(
          {
            localPath: local?.localPath,
            onDevice: local?.onDevice,
            model,
            meeting: e.kind !== 'dictation',
            dir,
            language: p.language,
            signal,
            cloudModel: p.cloudModel,
            apiKey: model === 'openai' ? p.keys.openai : undefined,
          },
          group.map((window) => window.input),
        )
        if (stats) stats.recognizeMs += performance.now() - recognizeStart
        signal?.throwIfAborted()
        for (const [
          position,
          { region, second, ownedStart, ownedEnd, firstSample },
        ] of group.entries()) {
          const result = second
            ? results[position].flatMap((segment) =>
                splitSpeakerTurn(segment, (second.first - firstSample) / samplesPerMs),
              )
            : results[position]
          progress?.(
            (completed + work * prepared + (ownedEnd - coreFirst) * windowWeight * (1 - prepared)) /
              total,
          )
          for (const segment of result) {
            const start = segment.start + firstSample / samplesPerMs
            const end = segment.end + firstSample / samplesPerMs
            const midpoint = ((start + end) / 2) * samplesPerMs
            if (midpoint < ownedStart || midpoint >= ownedEnd) continue
            const turn = second && midpoint >= second.first ? second : region
            segments.push({
              text: segment.text,
              start,
              end,
              channel,
              ...(turn.speaker !== undefined &&
              (previousRegion ? previousRegion.speaker !== turn.speaker : !turn.continuesPrevious)
                ? { turnStart: true }
                : {}),
            })
            previousRegion = turn
          }
        }
      }
      signal?.throwIfAborted()
      completed += work
      if (preparing && checkpoint) {
        checkpoint.segments = segments.slice()
        checkpoint.through = coreEnd
      }
      progress?.(completed / total)
      if (!overlap) pending = next()
    }
  } finally {
    activity.close()
    releaseModel?.()
  }
  signal?.throwIfAborted()
  return segments
}
