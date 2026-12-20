import type { Entry, Preferences, RecordingObjectLink, Topic, TopicEvidence } from './domain'
import {
  maxTopicLinks,
  normalizeTopicText,
  topicEnabled,
  topicKey,
  recordingCatalog,
  linkSuggestion,
  topicTypeKey,
} from './objects'

const words = (value: string) => new Set(normalizeTopicText(value).match(/[\p{L}\p{N}]{3,}/gu))

// Build once per analysis. Each chunk probes its distinct words instead of scanning
// the transcript for every name in the library. Aliases never leave this index.
export function nameIndex(all: Entry[]) {
  const tokens = new Map<string, Set<Topic>>()
  for (const e of all) {
    if (e.deleted || e.kind === 'dictation') continue
    for (const topic of e.objects) {
      if (topic.type === 'file' || topic.type === 'link') continue
      for (const word of words([topic.title, ...(topic.aliases ?? [])].join(' '))) {
        const bucket = tokens.get(word)
        if (bucket) bucket.add(topic)
        else tokens.set(word, new Set([topic]))
      }
    }
  }
  return (segments: Entry['segments'], allowed?: ReadonlySet<string>, notes = '') => {
    const scores = new Map<Topic, number>()
    for (const word of words([notes, ...segments.map((s) => s.text)].join(' '))) {
      for (const item of tokens.get(word) ?? []) {
        if (!allowed || allowed.has(topicTypeKey(item))) scores.set(item, (scores.get(item) ?? 0) + 1)
      }
    }
    const names = new Map<string, { type: string; title: string }>()
    for (const [topic] of [...scores].sort((a, b) => b[1] - a[1])) {
      names.set(topicKey(topic), {
        type: topic.customType ?? topic.type,
        title: topic.title.slice(0, 240),
      })
      if (names.size === 60) break
    }
    return [...names.values()]
  }
}

function addEvidence(topic: Topic, evidence: TopicEvidence[] | undefined) {
  if (!evidence?.length) return topic.evidence
  const unique = new Map<string, TopicEvidence>()
  for (const item of [...(topic.evidence ?? []), ...evidence]) {
    const key = item.channel + ':' + item.at
    if (!unique.has(key)) unique.set(key, item)
  }
  return [...unique.values()].slice(0, 8)
}

export function mergeAnalyzedObjects(current: Topic[], incoming: Topic[]) {
  const result = [...current]
  const indexes = new Map<string, number>()
  const ids = new Map<string, string>()
  for (const [index, topic] of current.entries()) {
    const key = topicKey(topic)
    if (!indexes.has(key)) indexes.set(key, index)
  }
  for (const topic of incoming) {
    const key = topicKey(topic)
    const index = indexes.get(key)
    if (index === undefined) {
      indexes.set(key, result.length)
      result.push({ ...topic, related: undefined })
      ids.set(topic.id, topic.id)
    } else {
      const existing = result[index]
      result[index] = {
        ...existing,
        description:
          existing.origin === 'manual'
            ? existing.description
            : (existing.description ?? topic.description),
        assignee:
          existing.origin === 'manual' ? existing.assignee : (existing.assignee ?? topic.assignee),
        ...(existing.origin === 'analysis' && !existing.priority && topic.priority
          ? { priority: topic.priority }
          : {}),
        evidence: addEvidence(existing, topic.evidence),
        ...(!existing.noteQuote && topic.noteQuote ? { noteQuote: topic.noteQuote } : {}),
      }
      ids.set(topic.id, existing.id)
    }
  }
  for (const topic of incoming) {
    const index = indexes.get(topicKey(topic))!
    const target = result[index]
    const links = (topic.related ?? []).flatMap((id) => {
      const mapped = ids.get(id)
      return mapped && mapped !== target.id ? [mapped] : []
    })
    if (topic.related)
      result[index] = {
        ...target,
        related: [...new Set([...(target.related ?? []), ...links])].slice(0, maxTopicLinks),
      }
  }
  return result
}

export function newSuggestions(incoming: Topic[], all: Entry[], prefs: Preferences, entry?: Entry) {
  const excluded = new Set(prefs.excludedAnalysisTypes)
  return resolveMatches(
    incoming.filter((topic) => !excluded.has(topicTypeKey(topic))),
    all,
    prefs,
    entry,
  )
}

function resolveMatches(incoming: Topic[], all: Entry[], prefs: Preferences, entry?: Entry) {
  if (prefs.objectMode === 'off' || (!prefs.showTasks && !prefs.showObjects) || !incoming.length)
    return []
  const { byId, lookup } = recordingCatalog(all)
  const attached = new Set(entry?.objects.map(topicKey))
  for (const link of entry?.objectLinks ?? []) {
    const target = byId.get(link.topicId)
    if (target) attached.add(topicKey(target))
  }
  const matches: Topic[] = []
  for (const topic of incoming) {
    if (!topicEnabled(prefs, topic)) continue
    const target = lookup(topic)
    if (target === null || attached.has(topicKey(target ?? topic))) continue
    if (!target) matches.push(topic)
    else if (entry && topicEnabled(prefs, target)) {
      const match = linkSuggestion(topic, target)
      if (match) matches.push(match)
    }
  }
  return mergeAnalyzedObjects([], matches)
}

function reference(topic: Topic, topicId: string): RecordingObjectLink {
  const { at, channel, evidence, noteQuote, related } = topic
  return { topicId, at, channel, evidence, noteQuote, related }
}

// Manual links and reviewed suggestions update only the recording. The target
// keeps its own identity, revision and fields even when it is renamed later.
export function linkObject(
  entry: Entry,
  topicId: string,
  linked: boolean,
  all: Entry[],
  prefs: Preferences,
) {
  if (entry.kind === 'dictation' || entry.objectRecord) return
  const { byId, lookup } = recordingCatalog(all)
  const target = byId.get(topicId)
  if (!target || !topicEnabled(prefs, target)) return
  const links = entry.objectLinks ?? []
  if (!linked) {
    const kept = links.filter((link) => link.topicId !== topicId)
    return { objectLinks: kept.length ? kept : undefined }
  }
  const key = topicKey(target)
  if (
    entry.objects.some((item) => topicKey(item) === key) ||
    links.some((link) => {
      const item = byId.get(link.topicId)
      return item && topicKey(item) === key
    })
  )
    return
  const match = entry.suggestions?.find((item) => lookup(item)?.id === topicId)
  if (!match) return { objectLinks: [...links, { topicId, at: 0 }] }
  const { objectLinks, suggestions } = applySuggestions(
    entry,
    [{ ...match, existingId: topicId }],
    entry.suggestions!.filter((item) => item !== match),
  )
  return { objectLinks, suggestions }
}

export function reviewObjects(
  entry: Entry,
  accepted: string[],
  rejected: string[],
  all: Entry[],
  prefs: Preferences,
): Entry {
  if (entry.kind === 'dictation' || prefs.objectMode === 'off') return entry
  const proposals = entry.suggestions ?? []
  const accept = new Set(accepted)
  const reject = new Set(rejected)
  const remaining = proposals.filter(
    (topic) => !topicEnabled(prefs, topic) || (!accept.has(topic.id) && !reject.has(topic.id)),
  )
  // Recheck at approval, since another recording or sync may have added a match.
  const incoming = resolveMatches(
    proposals.filter((topic) => accept.has(topic.id) && !reject.has(topic.id)),
    all,
    prefs,
    entry,
  )
  return applySuggestions(entry, incoming, remaining)
}

export function applySuggestions(entry: Entry, incoming: Topic[], remaining: Topic[]): Entry {
  const objects = [...entry.objects]
  const objectLinks = [...(entry.objectLinks ?? [])]
  const ids = new Set([...objects.map((t) => t.id), ...objectLinks.map((link) => link.topicId)])
  const remap = new Map(incoming.map((topic) => [topic.id, topic.existingId ?? topic.id]))
  for (const id of remap.values()) ids.add(id)
  const edges = new Map((entry.suggestions ?? []).map((topic) => [topic.id, new Set(topic.related)]))
  const pendingIds = new Set(remaining.map((topic) => topic.id))
  function related(topic: Topic, pending: boolean) {
    const result = new Set<string>()
    for (const other of edges.get(topic.id) ?? topic.related ?? []) {
      const id = remap.get(other) ?? other
      if (id === (topic.existingId ?? topic.id)) continue
      if (ids.has(id) || (pending && pendingIds.has(id))) result.add(id)
      else if (!pending && pendingIds.has(id)) edges.get(id)?.add(topic.id)
    }
    return [...result].slice(0, maxTopicLinks)
  }
  for (const topic of incoming) {
    const value = { ...topic, related: related(topic, false) }
    if (topic.existingId) objectLinks.push(reference(value, topic.existingId))
    else objects.push(value)
  }
  const pending = remaining.map((topic) => ({ ...topic, related: related(topic, true) }))
  return {
    ...entry,
    objects,
    objectLinks: objectLinks.length ? objectLinks : undefined,
    suggestions: pending.length ? pending : undefined,
  }
}
