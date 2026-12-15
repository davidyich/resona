import type { Segment } from '../desktop/domain'

export type TranscriptGroup = { first: number; last: number; segment: Segment }

// Presentation only: keep the original indices, timestamps and text for editing,
// evidence links, search and seeking. Legacy speaker IDs are not trustworthy.
export function transcriptGroups(segments: Segment[]): TranscriptGroup[] {
  const groups: TranscriptGroup[] = []
  for (let row = 0; row < segments.length; row++) {
    const segment = segments[row]
    const previous = groups.at(-1)
    if (
      previous &&
      previous.segment.channel === segment.channel &&
      previous.segment.speaker === segment.speaker &&
      !segment.turnStart &&
      segment.start >= previous.segment.end &&
      segment.start - previous.segment.end <= 2500 &&
      segment.end - previous.segment.start <= 45_000 &&
      previous.segment.text.length + segment.text.length <= 640
    ) {
      previous.last = row
      previous.segment = {
        ...previous.segment,
        end: segment.end,
        text: previous.segment.text + ' ' + segment.text,
      }
    } else groups.push({ first: row, last: row, segment: { ...segment } })
  }
  return groups
}

// An edit can span a number of timed phrases. Keep each untouched word with
// its source phrase, distributing only the replacement across the affected span.
// Never shrink the segment array: object evidence and seeking use its timestamps.
export function editParagraph(original: Segment[], value: string) {
  const words = value.trim().match(/\S+/gu) ?? []
  const before = original.flatMap((segment, row) =>
    (segment.text.match(/\S+/gu) ?? []).map((word) => ({ word, row })),
  )
  let left = 0
  while (left < before.length && before[left].word === words[left]) left++
  if (left === before.length && left === words.length) return original
  let right = 0
  while (
    right < Math.min(before.length, words.length) - left &&
    before[before.length - right - 1].word === words[words.length - right - 1]
  )
    right++

  const texts = original.map(() => [] as string[])
  const removed = before.length - left - right
  const inserted = words.length - left - right
  for (const [i, word] of words.entries()) {
    const source =
      i < left
        ? i
        : i >= words.length - right
          ? i - inserted + removed
          : left + Math.floor(((i - left) * removed) / inserted)
    const row = before[source]?.row ?? before.at(-1)?.row ?? 0
    texts[row].push(word)
  }
  return original.map((segment, row) => {
    const text = texts[row].join(' ')
    return text === segment.text ? segment : { ...segment, text }
  })
}
