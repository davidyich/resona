import type { Entry } from './domain'

export const maxRecordingDescription = 280

/** A short, plain-text preview, never a second rendering of the full note. */
export function compactDescription(text: string, limit = maxRecordingDescription) {
  const plain = text
    .replace(/&#(?:x20|32);/gi, ' ')
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
    .split(/\r?\n/)
    .filter((line) => !/^\s*(?:#{1,6}\s|\|?\s*:?-{3,})/.test(line))
    .map((line) => line.replace(/^\s*(?:>\s*|[-*+]\s+(?:\[[ xX]\]\s*)?|\d+\.\s+)/, ''))
    .join(' ')
    .replace(/[*_`~|]/g, '')
    .replace(/\s+/gu, ' ')
    .trim()
  if (plain.length <= limit) return plain
  const cut = plain.slice(0, limit - 1)
  const boundary = cut.lastIndexOf(' ')
  return cut.slice(0, boundary > limit * 0.65 ? boundary : cut.length).trimEnd() + '…'
}

export function recordingDescription(entry: Entry) {
  // An explicitly empty description is a deliberate user edit.
  if (entry.description !== undefined) return entry.description
  return compactDescription(
    entry.analysisSummary ||
      entry.notes ||
      entry.recordingNotes ||
      entry.segments
        .slice(0, 3)
        .map((segment) => segment.text)
        .join(' '),
  )
}

export function analyzedDescription(entry: Entry, description?: string) {
  return entry.descriptionSource === 'manual' || !description
    ? {}
    : { description: compactDescription(description), descriptionSource: 'ai' as const }
}
