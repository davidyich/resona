import { objectLabels, type Entry, type Preferences, type Topic } from './domain'

import { validFile, validWebLink } from './materials'

export const builtInTopicTypes = ['person', 'project', 'term', 'fact', 'task', 'file', 'link'] as const
export const maxTopicTitle = 240
export const maxTopicDescription = 3000
export const maxCustomType = 60
export const maxTopicLinks = 64
export const maxTopicAliases = 32
export function topicAliases(values: string[], title = '') {
  const aliases = new Map<string, string>()
  const canonical = normalizeTopicText(title)
  for (const raw of values) {
    const value = raw.trim().replace(/\s+/gu, ' ')
    const key = normalizeTopicText(value)
    if (key && key !== canonical && !aliases.has(key)) aliases.set(key, value)
  }
  return [...aliases.values()]
}
export function topicKeys(topic: Topic) {
  return [topicKey(topic), ...(topic.aliases ?? []).map((title) => topicKey({ ...topic, title }))]
}
export const maxTaskTags = 24
export const maxTaskTagLength = 48
export function taskTags(values: string[]) {
  const tags = new Map<string, string>()
  for (const value of values) {
    const tag = value
      .normalize('NFKC')
      .trim()
      .replace(/^[#\s]+/u, '')
      .replace(/\s+/gu, ' ')
    if (tag) tags.set(tag.toLowerCase(), tags.get(tag.toLowerCase()) ?? tag)
  }
  return [...tags.values()]
}
export const maxAssignee = 120
export const taskDurations = [15, 30, 45, 60, 90, 120, 180, 240] as const
export const defaultTaskMinutes = 30

export const normalizeTopicText = (value: string) =>
  value.normalize('NFKC').trim().replace(/\s+/gu, ' ').toLowerCase()

export function topicTypeKey(topic: Pick<Topic, 'type' | 'customType'>) {
  return topic.type === 'custom' ? 'custom:' + normalizeTopicText(topic.customType ?? '') : topic.type
}

export function topicKey(
  topic: Pick<Topic, 'type' | 'customType' | 'title'> &
    Partial<Pick<Topic, 'id' | 'origin' | 'file' | 'url'>>,
) {
  if (topic.type === 'file' && topic.file) return JSON.stringify(['file', topic.file.id])
  if (topic.type === 'link' && topic.url) return JSON.stringify(['link', new URL(topic.url).href])
  const title = normalizeTopicText(topic.title)
  // The localized fallback is a label, not a shared identity. Keep separate
  // manually created tasks independent without changing stored IDs or links.
  if (
    topic.type === 'task' &&
    topic.origin === 'manual' &&
    topic.id &&
    (title === 'новая задача' || title === 'new task')
  )
    return JSON.stringify(['task', 'untitled', topic.id])
  return JSON.stringify([topicTypeKey(topic), title])
}

export function customTypeNames(entries: Entry[], styles: Preferences['topicStyles'] = []) {
  const names = new Map<string, string>()
  for (const style of styles) if (style.name) names.set(style.key, style.name)
  for (const entry of entries) {
    if (entry.deleted) continue
    for (const topic of entry.objects) {
      if (topic.type !== 'custom' || !topic.customType) continue
      const key = topicTypeKey(topic)
      if (!names.has(key)) names.set(key, topic.customType)
    }
  }
  return [...names.values()]
}

export type TopicOccurrence = { topic: Topic; entry: Entry; when: number }
export type TopicGroup = {
  key: string
  primary: TopicOccurrence
  occurrences: TopicOccurrence[]
  links: Set<string>
}

type Visibility = Pick<Preferences, 'showTasks' | 'showObjects'>
export function topicEnabled(prefs: Visibility, topic: Pick<Topic, 'type'>) {
  return topic.type === 'task' ? prefs.showTasks : prefs.showObjects
}

export function objectIndex(entries: Entry[], prefs?: Visibility) {
  const occurrences = entries
    .filter((entry) => !entry.deleted)
    .flatMap((entry) =>
      entry.objects
        .filter((topic) => !prefs || topicEnabled(prefs, topic))
        .map((topic) => ({ entry, topic, when: entry.createdAt + topic.at })),
    )
    .sort((a, b) => b.when - a.when)
  const groups = new Map<string, TopicGroup>()
  const byId = new Map<string, string>()
  for (const occurrence of occurrences) {
    const { entry, topic } = occurrence
    const key = topicKey(topic)
    const group = groups.get(key)
    if (group) {
      group.occurrences.push(occurrence)
      if (entry.objectRecord && !group.primary.entry.objectRecord) group.primary = occurrence
    } else {
      groups.set(key, { key, primary: occurrence, occurrences: [occurrence], links: new Set() })
    }
    if (!byId.has(topic.id) || !entry.syncConflictOf) byId.set(topic.id, key)
  }
  for (const { topic } of occurrences) {
    const source = groups.get(topicKey(topic))!
    for (const id of topic.related ?? []) {
      const target = groups.get(byId.get(id) ?? '')
      if (!target || target === source) continue
      source.links.add(target.key)
      target.links.add(source.key)
    }
  }
  return { occurrences, groups, byId }
}

export function topicValid(value: unknown): value is Topic {
  if (!value || typeof value !== 'object') return false
  const o = value as Topic
  return (
    Object.hasOwn(objectLabels, o.type) &&
    (o.type === 'file' ? validFile(o.file) : o.file === undefined) &&
    (o.type === 'link' ? validWebLink(o.url) : o.url === undefined) &&
    (o.noteQuote === undefined || (typeof o.noteQuote === 'string' && o.noteQuote.length <= 500)) &&
    typeof o.id === 'string' &&
    typeof o.title === 'string' &&
    Number.isFinite(o.at) &&
    (o.channel == null || o.channel === 'mic' || o.channel === 'system') &&
    (o.status == null || (typeof o.status === 'string' && !!o.status && o.status.length <= 128)) &&
    (o.aliases == null ||
      (Array.isArray(o.aliases) &&
        o.aliases.length <= maxTopicAliases &&
        o.aliases.every(
          (alias) =>
            typeof alias === 'string' &&
            !!alias.trim() &&
            alias.length <= maxTopicTitle &&
            !alias.includes(','),
        ) &&
        topicAliases(o.aliases, o.title).length === o.aliases.length)) &&
    (o.done == null || typeof o.done === 'boolean') &&
    (o.inProgress == null || typeof o.inProgress === 'boolean') &&
    (o.scheduledAt == null ||
      (Number.isSafeInteger(o.scheduledAt) && Math.abs(o.scheduledAt) <= 253402300799999)) &&
    (o.durationMinutes == null || taskDurations.some((n) => n === o.durationMinutes)) &&
    (o.priority == null || ['low', 'normal', 'raised', 'high'].includes(o.priority)) &&
    (o.tags == null ||
      (Array.isArray(o.tags) &&
        o.tags.length <= maxTaskTags &&
        o.tags.every(
          (tag) =>
            typeof tag === 'string' &&
            !!tag.trim() &&
            tag.length <= maxTaskTagLength &&
            !tag.includes(','),
        ) &&
        taskTags(o.tags).length === o.tags.length)) &&
    (o.assignee == null || (typeof o.assignee === 'string' && o.assignee.length <= maxAssignee)) &&
    (o.type !== 'custom' ||
      (typeof o.customType === 'string' &&
        !!o.customType.trim() &&
        o.customType.length <= maxCustomType)) &&
    (o.description == null ||
      (typeof o.description === 'string' && o.description.length <= maxTopicDescription)) &&
    (o.origin == null || o.origin === 'manual' || o.origin === 'analysis') &&
    (o.related == null ||
      (Array.isArray(o.related) &&
        o.related.length <= maxTopicLinks &&
        o.related.every((id) => typeof id === 'string' && !!id && id.length <= 128))) &&
    (o.evidence == null ||
      (Array.isArray(o.evidence) &&
        o.evidence.length <= 8 &&
        o.evidence.every(
          (ev) =>
            ev &&
            (ev.channel === 'mic' || ev.channel === 'system') &&
            Number.isFinite(ev.at) &&
            typeof ev.quote === 'string' &&
            !!ev.quote.trim() &&
            ev.quote.length <= 500,
        )))
  )
}
