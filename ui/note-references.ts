import type { ReferenceEntry } from '../desktop/domain'
import { topicName } from '../desktop/domain'
import { topicTypeKey, normalizeTopicText } from '../desktop/objects'
import { entryKind, summaryLabel } from './entry-label'
import { t } from '../desktop/i18n'

export type NoteReference = {
  readonly href: string
  readonly entryId: string
  readonly topicId?: string
  readonly title: string
  readonly detail: string
  readonly kind: 'meeting' | 'note' | 'summary' | 'object'
  readonly typeKey?: string
}

export function noteReferences(
  entries: readonly ReferenceEntry[],
  query = '',
  currentEntryId?: string,
) {
  const needle = normalizeTopicText(query)
  const found: NoteReference[] = []
  const topics = new Set<string>()
  for (const entry of entries) {
    if (entry.deleted || entry.kind === 'dictation' || entry.status !== 'ready') continue
    if (!entry.objectRecord && entry.id !== currentEntryId) {
      const kind = entryKind(entry)
      if (kind !== 'dictation' && (!needle || normalizeTopicText(entry.title).includes(needle)))
        found.push({
          href: '#resona-entry-' + entry.id,
          entryId: entry.id,
          title: entry.title,
          detail:
            kind === 'summary'
              ? summaryLabel(entry)
              : kind === 'meeting'
                ? t('Встреча', 'Meeting')
                : t('Голосовая заметка', 'Voice note'),
          kind,
        })
    }
    for (const topic of entry.objects) {
      if (topics.has(topic.id)) continue
      topics.add(topic.id)
      if (
        needle &&
        ![topic.title, ...(topic.aliases ?? [])].some((value) =>
          normalizeTopicText(value).includes(needle),
        )
      )
        continue
      found.push({
        href: '#resona-object-' + topic.id,
        entryId: entry.id,
        topicId: topic.id,
        title: topic.title,
        detail: topic.customType || topicName(topic.type),
        kind: 'object',
        typeKey: topicTypeKey(topic),
      })
    }
  }
  return found
}

export function resolveNoteReference(entries: readonly ReferenceEntry[], href: string) {
  return noteReferences(entries).find((reference) => reference.href === href)
}
