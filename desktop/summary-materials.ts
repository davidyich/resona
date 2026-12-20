import type { Entry, Settings, Topic } from './domain'
import { newSuggestions } from './suggestions'
import { maxTopicTitle, maxTopicDescription, maxAssignee } from './objects'
import { webLinks, validWebLink } from './materials'
import { t } from './i18n'

export function summaryTasks(value: unknown, notes: string, all: Entry[], prefs: Settings): Topic[] {
  if (!Array.isArray(value)) return []
  const candidates: Topic[] = []
  for (const item of value.slice(0, 100)) {
    if (
      !item ||
      typeof item !== 'object' ||
      typeof item.title !== 'string' ||
      !item.title.trim() ||
      typeof item.quote !== 'string' ||
      item.quote.trim().length < 2 ||
      !notes.includes(item.quote.trim())
    )
      continue
    candidates.push({
      id: crypto.randomUUID(),
      type: 'task',
      at: 0,
      origin: 'analysis',
      title: item.title.trim().slice(0, maxTopicTitle),
      noteQuote: item.quote.trim().slice(0, 500),
      ...(typeof item.description === 'string'
        ? { description: item.description.slice(0, maxTopicDescription) }
        : {}),
      ...(typeof item.assignee === 'string' && item.quote.includes(item.assignee)
        ? { assignee: item.assignee.slice(0, maxAssignee) }
        : {}),
    })
  }
  // Pending suggestions also count: a repeated report must not offer them again.
  const known = all.map((e) => ({ ...e, objects: [...e.objects, ...(e.suggestions ?? [])] }))
  return newSuggestions(candidates, known, prefs)
}

export function summaryMaterials(sources: Entry[], all: Entry[]): string {
  const catalog = new Map(
    all
      .filter((e) => !e.deleted && e.kind !== 'dictation')
      .flatMap((e) => e.objects.map((o) => [o.id, o] as const)),
  )
  const seen = new Set<string>()
  const urls = new Set<string>()
  const links: string[] = []
  for (const e of sources) {
    const objects = [
      ...e.objects,
      ...(e.objectLinks ?? []).flatMap((ref) => catalog.get(ref.topicId) ?? []),
    ]
    for (const topic of objects) {
      if (!['file', 'link'].includes(topic.type) || seen.has(topic.id)) continue
      seen.add(topic.id)
      if (validWebLink(topic.url)) {
        const key = new URL(topic.url).href
        if (urls.has(key)) continue
        urls.add(key)
      }
      links.push(`- [${topic.title.replace(/[\[\]\\]/g, ' ')}](#resona-object-${topic.id})`)
    }
  }
  for (const e of sources) {
    for (const url of webLinks(
      [e.notes, e.recordingNotes, ...e.segments.map((s) => s.text)].join('\n'),
    )) {
      const key = new URL(url).href
      if (urls.has(key)) continue
      urls.add(key)
      links.push(`- [${new URL(url).hostname}](<${url}>)`)
    }
  }
  return links.length
    ? '\n\n## ' +
        t('Файлы и ссылки за период', 'Files and links from this period') +
        '\n\n' +
        links.join('\n')
    : ''
}
