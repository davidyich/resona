import type { Entry, Preferences, Topic } from './domain'
import { maxTopicLinks, topicEnabled, topicKey, topicKeys } from './objects'

// Examine the entire local index; only the bounded relevant names go to the provider.
export function relevantObjectNames(all: Entry[], segments: Entry['segments'], prefs?: Preferences) {
  const text = segments
    .map((s) => s.text)
    .join(' ')
    .normalize('NFKC')
    .toLowerCase()
  const names = new Map<string, { type: string; title: string; score: number }>()
  for (const e of all) {
    if (e.deleted || e.kind === 'dictation') continue
    for (const topic of e.objects) {
      if (topic.type === 'file' || topic.type === 'link') continue
      if (prefs && !topicEnabled(prefs, topic)) continue
      const title = topic.title.slice(0, 240)
      const words =
        [title, ...(topic.aliases ?? [])]
          .join(' ')
          .normalize('NFKC')
          .toLowerCase()
          .match(/[\p{L}\p{N}]{3,}/gu) ?? []
      const score = words.reduce((n, word) => n + Number(text.includes(word)), 0)
      if (score && !names.has(topicKey(topic)))
        names.set(topicKey(topic), { type: topic.customType ?? topic.type, title, score })
    }
  }
  return [...names.values()]
    .sort((a, b) => b.score - a.score)
    .slice(0, 60)
    .map(({ type, title }) => ({ type, title }))
}

export function newSuggestions(incoming: Topic[], all: Entry[], prefs: Preferences) {
  if (prefs.objectMode === 'off' || (!prefs.showTasks && !prefs.showObjects) || !incoming.length)
    return []
  const keys = new Set(
    all
      .filter((e) => !e.deleted && e.kind !== 'dictation')
      .flatMap((e) => e.objects.flatMap(topicKeys)),
  )
  const result = incoming.filter((topic) => {
    const key = topicKey(topic)
    if (!topicEnabled(prefs, topic) || keys.has(key)) return false
    keys.add(key)
    return true
  })
  const ids = new Set(result.map((topic) => topic.id))
  return result.map((topic) => ({
    ...topic,
    related: topic.related?.filter((id) => id !== topic.id && ids.has(id)),
  }))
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
  const incoming = newSuggestions(
    proposals.filter((topic) => accept.has(topic.id) && !reject.has(topic.id)),
    [...all.filter((e) => e.id !== entry.id), entry],
    prefs,
  )
  const ids = new Set([...entry.objects, ...incoming].map((topic) => topic.id))
  const pendingIds = new Set(remaining.map((topic) => topic.id))
  const links = new Map(proposals.map((topic) => [topic.id, new Set(topic.related)]))
  // Store edges to undecided items only on the pending side until both ends exist.
  const added = incoming.map((topic) => {
    const related = [...(links.get(topic.id) ?? [])]
    for (const id of related) if (pendingIds.has(id)) links.get(id)?.add(topic.id)
    return { ...topic, related: related.filter((id) => id !== topic.id && ids.has(id)) }
  })
  const pending = remaining.map((topic) => ({
    ...topic,
    related: [...(links.get(topic.id) ?? [])]
      .filter((id) => id !== topic.id && (ids.has(id) || pendingIds.has(id)))
      .slice(0, maxTopicLinks),
  }))
  return {
    ...entry,
    objects: [...entry.objects, ...added],
    suggestions: pending.length ? pending : undefined,
  }
}
