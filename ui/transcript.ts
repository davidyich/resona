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
