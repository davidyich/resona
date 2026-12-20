import { maxRecordingFileBytes, type RecordingFile, type Topic } from './domain'

export function isMarkdownFile(file: RecordingFile) {
  return /\.(md|markdown)$/i.test(file.name)
}

export function supportsContextText(file: RecordingFile) {
  return file.size <= 1024 * 1024 && /\.(?:txt|md|markdown|csv|tsv|srt|vtt)$/i.test(file.name)
}

export function validFile(value?: RecordingFile): value is RecordingFile {
  return (
    !!value &&
    typeof value.id === 'string' &&
    /^[a-f\d]{8}-(?:[a-f\d]{4}-){3}[a-f\d]{12}$/i.test(value.id) &&
    typeof value.name === 'string' &&
    !!value.name.trim() &&
    value.name.length <= 255 &&
    !/[\\/\x00-\x1f]/.test(value.name) &&
    value.name !== '.' &&
    value.name !== '..' &&
    Number.isSafeInteger(value.size) &&
    value.size >= 0 &&
    value.size <= maxRecordingFileBytes &&
    typeof value.mime === 'string' &&
    /^[\w.+-]+\/[\w.+-]+$/.test(value.mime) &&
    value.preview === undefined
  )
}

export function validWebLink(value: unknown): value is string {
  if (
    typeof value !== 'string' ||
    value.length > 4096 ||
    !/^https?:\/\//i.test(value) ||
    /[\s\\\x00-\x1f]/u.test(value)
  )
    return false
  try {
    const url = new URL(value)
    return !!url.hostname && !url.username && !url.password
  } catch {
    return false
  }
}

// Keep case-sensitive paths, fragments and query strings intact. A closing
// parenthesis belongs to the URL only if the URL has a matching opening one.
export function webLinks(text: string) {
  const links = new Map<string, string>()
  for (const match of text.matchAll(/\bhttps?:\/\/[^\s<>"'«»“”]+/giu)) {
    let value = match[0].replace(/[.,!?;:…]+$/u, '')
    for (const [left, right] of [
      ['(', ')'],
      ['[', ']'],
      ['{', '}'],
    ]) {
      const extra = value.split(right).length - value.split(left).length
      for (let i = 0; i < extra && value.endsWith(right); i++) value = value.slice(0, -1)
    }
    if (!validWebLink(value)) continue
    const key = new URL(value).href
    if (!links.has(key)) links.set(key, value)
  }
  return [...links.values()]
}

export function linkObjects(text: string): Topic[] {
  return webLinks(text).map((url) => ({
    id: crypto.randomUUID(),
    type: 'link',
    url,
    title: url
      .replace(/^https?:\/\//i, '')
      .replace(/\/$/, '')
      .slice(0, 240),
    at: 0,
    origin: 'manual',
  }))
}
