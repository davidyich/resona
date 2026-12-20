import { maxAssistantReferences, type AssistantReference, type Entry, type Settings } from './domain'
import { t } from './i18n'
import { supportsContextText } from './materials'
import { topicEnabled } from './objects'
import { LibraryIndex, type SearchHit } from './retrieval'

export type ReadAttachment = (entryId: string, fileId: string) => Buffer | undefined
export type ContextCoverage = {
  truncated: boolean
  omittedSources: number
  unreadableSources: number
}
const contextBudget = 96_000
const sourceBudget = 8_000
const key = (ref: AssistantReference) => JSON.stringify([ref.entryId, ref.topicId])
const unavailable = () =>
  Error(
    t(
      'Выбранный источник недоступен. Выберите его заново.',
      'A selected source is unavailable. Select it again.',
    ),
  )

/** Resolve and traverse only library links. No network URLs or filesystem paths are followed. */
export function assistantContext(
  entries: Entry[],
  settings: Settings,
  references: AssistantReference[],
  question: string,
  readAttachment?: ReadAttachment,
  options: { followLinks?: boolean } = {},
) {
  if (!Array.isArray(references) || references.length > maxAssistantReferences) throw unavailable()
  const visible = entries.filter((e) => !e.deleted && e.status === 'ready' && e.kind !== 'dictation')
  const byEntry = new Map(visible.map((e) => [e.id, e]))
  const byObject = new Map(
    visible.flatMap((e) =>
      e.objects
        .filter((o) => topicEnabled(settings, o))
        .map((o) => [o.id, { entryId: e.id, topicId: o.id }] as const),
    ),
  )
  const queue: AssistantReference[] = []
  const seen = new Set<string>()
  const omitted = new Set<string>()
  let unreadableSources = 0
  function resolve(ref: AssistantReference) {
    const e = byEntry.get(ref.entryId)
    if (!e || (!ref.topicId && e.objectRecord)) return
    const object =
      ref.topicId !== undefined
        ? e.objects.find((o) => o.id === ref.topicId && topicEnabled(settings, o))
        : undefined
    if (ref.topicId !== undefined && !object) return
    return { entry: e, object }
  }
  function enqueue(ref: AssistantReference) {
    const id = key(ref)
    if (seen.has(id)) return
    seen.add(id)
    if (!resolve(ref)) {
      unreadableSources++
      return
    }
    if (queue.length === maxAssistantReferences) {
      omitted.add(id)
      return
    }
    queue.push(ref)
  }
  for (const ref of references) {
    if (
      !ref ||
      typeof ref.entryId !== 'string' ||
      (ref.topicId !== undefined && typeof ref.topicId !== 'string') ||
      seen.has(key(ref)) ||
      !resolve(ref)
    )
      throw unavailable()
    enqueue(ref)
  }
  const raw: { hit: SearchHit; body: string }[] = []
  for (let cursor = 0; cursor < queue.length; cursor++) {
    const resolved = resolve(queue[cursor])
    if (!resolved) continue
    const { entry: e, object } = resolved
    let body: string
    const links: AssistantReference[] = []
    if (object) {
      let fileText = ''
      if (object.file && supportsContextText(object.file)) {
        try {
          const bytes = readAttachment?.(e.id, object.file.id)
          if (bytes) {
            fileText = new TextDecoder('utf-8', { fatal: true }).decode(bytes)
          } else unreadableSources++
        } catch {
          unreadableSources++
        }
      } else if (object.file) unreadableSources++
      body = [
        object.file?.name || object.title,
        object.customType,
        object.description,
        object.url,
        object.assignee,
        object.noteQuote,
        ...(object.evidence ?? []).map((item) => item.quote),
        fileText,
      ]
        .filter(Boolean)
        .join('\n')
      for (const id of object.related ?? []) {
        const ref = byObject.get(id)
        if (ref) links.push(ref)
      }
    } else {
      body = [e.notes, e.recordingNotes, ...e.segments.map((segment) => segment.text)]
        .filter(Boolean)
        .join('\n')
      // Include high-scoring passages before a long transcript is shortened.
      if (body.length > sourceBudget) {
        const excerpts = new LibraryIndex().search(
          [e],
          { ...settings, showTasks: false, showObjects: false },
          question,
          3,
          3,
        )
        body = [e.notes.slice(0, 2000), ...excerpts.map((hit) => hit.snippet), body]
          .filter(Boolean)
          .join('\n')
      }
      for (const id of e.summarySources ?? []) links.push({ entryId: id })
      for (const topic of e.objects)
        if (topicEnabled(settings, topic)) links.push({ entryId: e.id, topicId: topic.id })
      for (const linked of e.objectLinks ?? []) {
        const ref = byObject.get(linked.topicId)
        if (ref) links.push(ref)
      }
    }
    for (const match of body.matchAll(/#resona-(entry|object)-([\w-]+)/g)) {
      const ref = match[1] === 'entry' ? { entryId: match[2] } : byObject.get(match[2])
      if (ref) links.push(ref)
    }
    if (options.followLinks !== false) for (const ref of links) enqueue(ref)
    raw.push({
      hit: {
        id: e.id,
        kind: e.kind,
        title: e.title.slice(0, 240),
        snippet: '',
        ...(object ? { objectId: object.id, objectTitle: object.title, objectType: object.type } : {}),
      },
      body: body || e.title,
    })
  }
  const limit = Math.min(sourceBudget, Math.floor(contextBudget / Math.max(raw.length, 1)))
  const truncated = omitted.size > 0 || raw.some((item) => item.body.length > limit)
  const sources = raw.map(({ hit, body }) => ({ ...hit, snippet: body.slice(0, limit) }))
  return {
    sources,
    coverage: { truncated, omittedSources: omitted.size, unreadableSources } satisfies ContextCoverage,
  }
}
