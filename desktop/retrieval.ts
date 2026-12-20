import type { Entry, Kind, Preferences, TopicType } from './domain'
import { topicEnabled } from './objects'

export type SearchHit = {
  id: string
  title: string
  snippet: string
  at?: number
  kind: Kind
  objectId?: string
  objectTitle?: string
  objectType?: TopicType
  field?: 'title' | 'description' | 'notes' | 'recordingNotes' | 'transcript' | 'object'
}
type Chunk = { hit: SearchHit; terms: Set<string>; objectType?: string }
type Cached = {
  updatedAt: number
  notes: string
  recordingNotes?: string
  title: string
  description?: string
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
        old.description === entry.description &&
        old.notes === entry.notes &&
        old.recordingNotes === entry.recordingNotes &&
        old.segments === entry.segments &&
        old.objects === entry.objects
      )
        continue
      if (old) this.remove(old)
      const built: Chunk[] = []
      const append = (
        text: string,
        context: Partial<
          Pick<SearchHit, 'at' | 'objectId' | 'objectType' | 'objectTitle' | 'field'>
        > = {},
      ) => {
        for (const snippet of chunks(text)) {
          const hit: SearchHit = {
            id: entry.id,
            kind: entry.kind,
            title: entry.title.slice(0, 240),
            snippet,
            ...context,
          }
          built.push({ hit, terms: new Set(tokens(snippet)), objectType: context.objectType })
        }
      }
      // Standalone object title/notes must not bypass object visibility.
      if (!entry.objectRecord) {
        append(entry.notes, { field: 'notes' })
        append(entry.description ?? '', { field: 'description' })
        append(entry.recordingNotes ?? '', { field: 'recordingNotes' })
        // Keep adjacent utterances together for context, including replies without the keyword.
        let passage = '',
          start = 0
        for (const segment of entry.segments) {
          if (passage && passage.length + segment.text.length > 780) {
            append(passage, { at: start, field: 'transcript' })
            passage = ''
          }
          if (!passage) start = segment.start
          passage += (passage ? ' ' : '') + segment.text
        }
        if (passage) append(passage, { at: start, field: 'transcript' })
        append(entry.title, { field: 'title' })
      }
      for (const object of entry.objects)
        append(
          [
            object.title,
            object.file?.name,
            object.url,
            ...(object.aliases ?? []),
            object.description,
            object.assignee,
            ...(object.tags ?? []),
          ]
            .filter(Boolean)
            .join(' '),
          {
            at: object.noteQuote || object.file || object.url ? undefined : object.at,
            objectId: object.id,
            objectType: object.type,
            objectTitle: object.title,
            field: 'object',
          },
        )
      const cached = {
        updatedAt: entry.updatedAt,
        title: entry.title,
        description: entry.description,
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
      const matches = new Set(this.postings.get(word))
      // Partial names and file names are useful while typing as well as on Enter.
      if (word.length >= 2)
        for (const [term, chunks] of this.postings)
          if (term !== word && term.startsWith(word)) for (const chunk of chunks) matches.add(chunk)
      if (!matches.size) continue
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
      // Objects are independent results; a matching transcript cannot hide them.
      const key = hit.id + (hit.objectId ? ':' + hit.objectId : '')
      const group = best.get(key) ?? []
      if (
        group.some(
          (item) =>
            item.hit.snippet === hit.snippet && item.hit.field === hit.field && item.hit.at === hit.at,
        )
      )
        continue
      // A title that matched in the transcript adds no context by itself.
      if (group.length && hit.snippet === hit.title && score <= group[0].score) continue
      if (group.length >= perEntry && group[group.length - 1].score >= score) continue
      group.push({ hit, score })
      group.sort((a, b) => b.score - a.score)
      if (group.length > perEntry) group.pop()
      best.set(key, group)
    }
    return [...best.values()]
      .flat()
      .sort((a, b) => b.score - a.score)
      .slice(0, Math.floor(limit))
      .map(({ hit }) => ({ ...hit }))
  }
}
