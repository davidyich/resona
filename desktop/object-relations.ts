import type { Entry } from './domain'
import { objectIndex } from './objects'
import { unlinkObjectMentions } from './object-mentions'
import { detachRecordingMentions } from './recording-mentions'

export type UnlinkRelation = { sourceId: string; targetId: string }

// Resolve grouped occurrences, including recording references, before editing.
// A displayed undirected edge may have been stored on either or both sides.
export function unlinkRelations(
  entries: Entry[],
  pairs: readonly UnlinkRelation[],
  deleted = new Set<string>(),
): { before: Entry; after: Entry }[] {
  const index = pairs.length ? objectIndex(entries) : undefined
  // A conflict copy may still own the same ID.
  if (deleted.size)
    for (const entry of entries) for (const topic of entry.objects) deleted.delete(topic.id)
  const removed = new Map<string, Set<string>>()
  for (const { sourceId, targetId } of pairs) {
    if (!index) break
    const a = index.byId.get(sourceId),
      b = index.byId.get(targetId)
    if (!a || !b || a === b) continue
    const aIds = [...index.byId].filter(([, key]) => key === a).map(([id]) => id)
    const bIds = [...index.byId].filter(([, key]) => key === b).map(([id]) => id)
    for (const [sources, targets] of [
      [aIds, bIds],
      [bIds, aIds],
    ])
      for (const id of sources) removed.set(id, new Set([...(removed.get(id) ?? []), ...targets]))
  }
  return entries.flatMap((before) => {
    if (before.deleted) return []
    const notes = deleted.size ? unlinkObjectMentions(before.notes, deleted) : before.notes
    const recording = detachRecordingMentions(before, deleted)
    let changed = !!recording || notes !== before.notes
    const strip = <T extends { related?: string[]; description?: string }>(item: T, id: string): T => {
      const pair = removed.get(id)
      const targets = pair && deleted.size ? new Set([...deleted, ...pair]) : (pair ?? deleted)
      if (!targets.size) return item
      const related = item.related?.filter((id) => !targets.has(id))
      const description =
        item.description === undefined ? undefined : unlinkObjectMentions(item.description, targets)
      if (related?.length === item.related?.length && description === item.description) return item
      changed = true
      return { ...item, related, ...(item.description !== undefined ? { description } : {}) }
    }
    const objects = before.objects.map((topic) => strip(topic, topic.id))
    const objectLinks = before.objectLinks
      ?.filter((link) => !deleted.has(link.topicId))
      .map((link) => strip(link, link.topicId))
    return changed || objectLinks?.length !== before.objectLinks?.length
      ? [{ before, after: { ...before, ...recording, notes, objects, objectLinks } }]
      : []
  })
}
