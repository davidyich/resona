import { SAMPLE_RATE, type Segment } from './types'

// VAD slices on a sparse meeting track can begin with a long run of exact
// digital zeros. GigaAM v4 can return a successful but empty transcript for
// these slices. Retain one 25 ms analysis frame before the first signal.
// Work in original sample coordinates so token times stay on the source track.
export function gigaamWindow(samples: Float32Array, start: number, end: number) {
  let first = start
  while (first < end && samples[first] === 0) first++
  if (first === end) return
  let last = end
  while (last > first && samples[last - 1] === 0) last--
  return {
    start: Math.max(start, first - SAMPLE_RATE / 40),
    end: Math.min(end, last + SAMPLE_RATE / 4),
  }
}

// Keep a short interjection in the same decoder input as its neighbor.
// Use the original text so punctuation and normalized spellings survive.
export function splitSpeakerTurn(segment: Segment, cut: number) {
  const { wordStarts, text, start, end } = segment
  if (
    !wordStarts ||
    cut <= start ||
    cut >= end ||
    wordStarts.some(
      (time, i) =>
        !Number.isFinite(time) || time < start || time >= end || (i > 0 && time < wordStarts[i - 1]),
    )
  )
    return [segment]
  const index = wordStarts.findIndex((time) => time >= cut)
  if (index <= 0) return [segment]
  const words = [...text.matchAll(/\S+/gu)]
  if (words.length !== wordStarts.length) return [segment]
  const at = words[index].index
  return [
    { start, end: Math.round(cut), text: text.slice(0, at).trimEnd() },
    { start: wordStarts[index], end, text: text.slice(at) },
  ]
}
