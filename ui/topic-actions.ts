import type { Entry, Topic } from '../desktop/domain'
import type { TopicOccurrence } from '../desktop/objects'
import { translateMessage } from '../desktop/i18n'
import { busy, call, toast } from './common'

import type { UnlinkRelation } from '../desktop/object-relations'
export type { UnlinkRelation }

// The topic belongs to one source entry. Keep its revision from the moment editing began.
export async function saveTopic(
  occurrence: TopicOccurrence | undefined,
  topic: Topic,
  typeDescription?: string,
  unlinkRelations?: UnlinkRelation[],
) {
  const newTypes =
    topic.customType && typeDescription
      ? [{ name: topic.customType, description: typeDescription }]
      : undefined
  if (!occurrence) return call<Entry>({ op: 'createObject', object: topic, newTypes })
  const { entry } = occurrence
  if (busy(entry) || topic.id !== occurrence.topic.id) return
  return call<Entry>({
    op: 'save',
    newTypes,
    unlinkRelations,
    id: entry.id,
    revision: entry.updatedAt,
    patch: {
      ...(entry.objectRecord ? { title: topic.title } : {}),
      objects: entry.objects.map((object) => (object.id === topic.id ? topic : object)),
    },
  })
}

export async function removeTopic({ entry, topic }: TopicOccurrence) {
  if (busy(entry)) return false
  if (!entry.objectRecord) {
    return !!(await call<Entry>({
      op: 'save',
      id: entry.id,
      revision: entry.updatedAt,
      patch: { objects: entry.objects.filter((object) => object.id !== topic.id) },
    }))
  }
  try {
    await window.resona.invoke({ op: 'delete', id: entry.id, revision: entry.updatedAt })
    return true
  } catch (error) {
    toast(translateMessage(error instanceof Error ? error.message : String(error)))
    return false
  }
}
