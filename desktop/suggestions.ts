import type { Entry, Preferences, Topic } from './domain'
import { topicEnabled, topicKey } from './objects'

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
      if (prefs && !topicEnabled(prefs, topic)) continue
      const title = topic.title.slice(0, 240)
      const words = title.toLowerCase().match(/[\p{L}\p{N}]{3,}/gu) ?? []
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
  const keys = new Set(
    all.filter((e) => !e.deleted && e.kind !== 'dictation').flatMap((e) => e.objects.map(topicKey)),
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
  all: Entry[],
  prefs: Preferences,
): Entry {
  if (entry.kind === 'dictation' || prefs.objectMode === 'off')
    return { ...entry, suggestions: undefined }
  const selected = new Set(accepted)
  const incoming = newSuggestions(
    (entry.suggestions ?? []).filter((topic) => selected.has(topic.id)),
    [...all.filter((e) => e.id !== entry.id), entry],
    prefs,
  )
  // Existing objects and links stay untouched. Rejected proposals cannot leave dangling links.
  return { ...entry, objects: [...entry.objects, ...incoming], suggestions: undefined }
}
