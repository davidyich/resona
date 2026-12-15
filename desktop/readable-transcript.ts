import { closeSync, lstatSync, openSync, readSync } from 'node:fs'
import type { Entry } from './domain'

export const transcriptFilename = 'transcript.txt'
export const transcriptHeader = (id: string) => `Resona transcript v1: ${id}\n`

// The marker distinguishes our one-way mirror from a user's same-named file.
// lstat deliberately rejects links, including dangling links.
export function managedTranscriptFile(path: string, id: string) {
  let descriptor: number | undefined
  try {
    if (!lstatSync(path).isFile()) return false
    descriptor = openSync(path, 'r')
    const header = Buffer.alloc(Buffer.byteLength(transcriptHeader(id)))
    const length = readSync(descriptor, header, 0, header.length, 0)
    return length === header.length && header.toString('utf8') === transcriptHeader(id)
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return false
    throw error
  } finally {
    if (descriptor !== undefined) closeSync(descriptor)
  }
}

function time(milliseconds: number) {
  const value = Math.max(0, Math.floor(milliseconds / 1000))
  return [Math.floor(value / 3600), Math.floor(value / 60) % 60, value % 60]
    .map((part) => String(part).padStart(2, '0'))
    .join(':')
}

export function readableTranscript(entry: Entry) {
  return [
    transcriptHeader(entry.id).trimEnd(),
    '',
    entry.title,
    '',
    'Notes',
    '-----',
    entry.notes,
    ...(entry.recordingNotes ? ['', 'Recording notes', '---------------', entry.recordingNotes] : []),
    '',
    'Transcript',
    '----------',
    ...entry.segments.map(
      (segment) =>
        `[${time(segment.start)}] ${segment.channel === 'mic' ? 'Microphone' : 'System'}: ${segment.text}`,
    ),
    '',
  ].join('\n')
}
