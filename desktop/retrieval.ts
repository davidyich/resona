import type { Entry, Kind, Preferences } from './domain'
import { topicEnabled } from './objects'

export type SearchHit = {
  id: string
  title: string
  snippet: string
  at?: number
  kind: Kind
  objectId?: string
}
type Chunk = { hit: SearchHit; terms: Set<string>; objectType?: string }
type Cached = {
  updatedAt: number
  notes: string
  recordingNotes?: string
  title: string
  segments: Entry['segments']
  objects: Entry['objects']
  chunks: Chunk[]
}
const normalize = (s: string) => s.normalize('NFKC').toLowerCase().replace(/ё/g, 'е')
const stops = new Set(
  'и в во на с со к по за для из у о об а но это как что где когда кто the a an of to in on for is are was were and or what where when who please пожалуйста'.split(
    ' ',
  ),
)
function tokens(s: string) {
  return [
    ...new Set(
      (normalize(s).match(/[\p{L}\p{N}]+/gu) ?? [])
        .filter((w) => !stops.has(w))
        .map((w) => {
          if (w.length < 5) return w
          return w.replace(
            /(?:иями|ами|ого|ему|ому|ыми|ими|ий|ый|ая|ое|ые|ов|ев|ам|ям|ах|ях|ей|ом|ем|ой|ую|юю|ing|ed|es|s)$/u,
            '',
          )
        }),
    ),
  ]
}
function chunks(text: string, size = 800) {
  const result: string[] = []
  const clean = text.replace(/\s+/gu, ' ').trim()
  for (let i = 0; i < clean.length; i += size - 120) {
    result.push(clean.slice(i, i + size))
    if (i + size >= clean.length) break
  }
  return result
}

/** Plaintext lives only in this process; rebuilding never writes a sidecar to disk. */
export class LibraryIndex {
  private cache = new Map<string, Cached>()
  private postings = new Map<string, Set<Chunk>>()
  private add(chunk: Chunk) {
    for (const word of chunk.terms) {
      let items = this.postings.get(word)
      if (!items) this.postings.set(word, (items = new Set()))
      items.add(chunk)
    }
  }
  private remove(cached: Cached) {
    for (const chunk of cached.chunks)
      for (const word of chunk.terms) {
        const items = this.postings.get(word)
        items?.delete(chunk)
        if (!items?.size) this.postings.delete(word)
      }
  }
  clear() {
    this.cache.clear()
    this.postings.clear()
  }
  search(entries: Entry[], prefs: Preferences, query: string, limit = 20, perEntry = 1): SearchHit[] {
    const terms = tokens(query.slice(0, 2000)).slice(0, 40)
    if (!terms.length || !Number.isFinite(limit) || limit <= 0) return []
    const present = new Set(entries.filter((e) => !e.deleted).map((e) => e.id))
    for (const [id, cached] of this.cache)
      if (!present.has(id)) {
        this.remove(cached)
        this.cache.delete(id)
      }
    for (const entry of entries) {
      if (entry.deleted) continue
      const old = this.cache.get(entry.id)
      if (
        old?.updatedAt === entry.updatedAt &&
        old.title === entry.title &&
        old.notes === entry.notes &&
        old.recordingNotes === entry.recordingNotes &&
        old.segments === entry.segments &&
        old.objects === entry.objects
      )
        continue
      if (old) this.remove(old)
      const built: Chunk[] = []
      const append = (text: string, at?: number, objectId?: string, objectType?: string) => {
        for (const snippet of chunks(text)) {
          const hit: SearchHit = {
            id: entry.id,
            kind: entry.kind,
            title: entry.title.slice(0, 240),
            snippet,
            ...(at !== undefined ? { at } : {}),
            ...(objectId ? { objectId } : {}),
          }
          built.push({ hit, terms: new Set(tokens(snippet)), objectType })
        }
      }
      // Standalone object title/notes must not bypass object visibility.
      if (!entry.objectRecord) {
        append(entry.notes)
        append(entry.recordingNotes ?? '')
        // Keep adjacent utterances together for context, including replies without the keyword.
        let passage = '',
          start = 0
        for (const segment of entry.segments) {
          if (passage && passage.length + segment.text.length > 780) {
            append(passage, start)
            passage = ''
          }
          if (!passage) start = segment.start
          passage += (passage ? ' ' : '') + segment.text
        }
        if (passage) append(passage, start)
        append(entry.title)
      }
      for (const object of entry.objects)
        append(
          [
            object.title,
            object.url,
            ...(object.aliases ?? []),
            object.description,
            object.assignee,
            ...(object.tags ?? []),
          ]
            .filter(Boolean)
            .join(' '),
          object.noteQuote || object.file || object.url ? undefined : object.at,
          object.id,
          object.type,
        )
      const cached = {
        updatedAt: entry.updatedAt,
        title: entry.title,
        notes: entry.notes,
        recordingNotes: entry.recordingNotes,
        segments: entry.segments,
        objects: entry.objects,
        chunks: built,
      }
      this.cache.set(entry.id, cached)
      for (const chunk of built) this.add(chunk)
    }
    const scores = new Map<Chunk, number>()
    for (const word of terms) {
      const matches = this.postings.get(word)
      if (!matches) continue
      const weight = 1 + Math.log(1 + this.cache.size / matches.size)
      for (const chunk of matches) scores.set(chunk, (scores.get(chunk) ?? 0) + weight)
    }
    const visible = (chunk: Chunk) => {
      if (chunk.hit.kind === 'dictation' && !prefs.showDictations) return false
      return !chunk.objectType || topicEnabled(prefs, { type: chunk.objectType as 'task' })
    }
    const best = new Map<string, { hit: SearchHit; score: number }[]>()
    for (const [chunk, score] of scores) {
      if (!visible(chunk)) continue
      const hit = chunk.hit
      const group = best.get(hit.id) ?? []
      if (group.some((item) => item.hit.snippet === hit.snippet)) continue
      // A title that matched in the transcript adds no context by itself.
      if (group.length && hit.snippet === hit.title && score <= group[0].score) continue
      if (group.length >= perEntry && group[group.length - 1].score >= score) continue
      group.push({ hit, score })
      group.sort((a, b) => b.score - a.score)
      if (group.length > perEntry) group.pop()
      best.set(hit.id, group)
    }
    return [...best.values()]
      .flat()
      .sort((a, b) => b.score - a.score)
      .slice(0, Math.min(50, Math.floor(limit)))
      .map(({ hit }) => ({ ...hit }))
  }
}
