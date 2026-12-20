import type { Entry, RecordingMention } from './domain'

// Capture notes stay plain text for search, transcripts, AI and older readers.
// Offsets are UTF-16 indices in that exact text, including line breaks.
export function validRecordingMentions(text: string, mentions: RecordingMention[]) {
  let end = 0
  return (
    Array.isArray(mentions) &&
    mentions.every((m) => {
      if (
        !m ||
        !Number.isInteger(m.from) ||
        !Number.isInteger(m.to) ||
        m.from < end ||
        m.from >= m.to ||
        m.to > text.length ||
        /[\r\n]/.test(text.slice(m.from, m.to)) ||
        typeof m.href !== 'string' ||
        !/^#resona-(entry|object)-\S+$/.test(m.href)
      )
        return false
      end = m.to
      return true
    })
  )
}

export function detachRecordingMentions(entry: Entry, deleted: ReadonlySet<string>) {
  const { recordingNotes: text, recordingMentions: marks } = entry
  if (!deleted.size || !text || !marks?.length) return
  const remaining: RecordingMention[] = []
  let offset = 0
  let result = ''
  let start = 0
  for (const { from, to, href } of marks) {
    if (href.startsWith('#resona-object-') && deleted.has(href.slice('#resona-object-'.length))) {
      result += text.slice(start, from)
      start = from + Number(text[from] === '@')
      offset += start - from
    } else remaining.push({ from: from - offset, to: to - offset, href })
  }
  if (remaining.length !== marks.length)
    return { recordingNotes: result + text.slice(start), recordingMentions: remaining }
}
