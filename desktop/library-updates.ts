import type { Entry, Snapshot, WindowState } from './domain'

export type EntryChanges = WindowState & {
  baseRevision: number
  revision: number
  changed: Entry[]
  order: string[]
  media: string[]
}

// The vault replaces a record object on every write. Keep weak references so
// removing a recording also releases it while the library window is hidden.
export class LibraryUpdates {
  private sent = new WeakSet<Entry>()
  revision?: number
  next(state: Snapshot, full = false): Snapshot | EntryChanges {
    const { entries, ...rest } = state
    const baseRevision = this.revision
    const changed =
      full || baseRevision === undefined ? entries : entries.filter((e) => !this.sent.has(e))
    this.sent = new WeakSet(entries)
    this.revision = state.revision
    if (baseRevision === undefined || changed.length === entries.length) return state
    return { ...rest, changed, baseRevision, order: entries.map((e) => e.id) }
  }
}

export function mergeChanges(
  previous: Pick<Snapshot, 'revision' | 'entries'> | undefined,
  changes: EntryChanges,
): Snapshot | undefined {
  const { baseRevision, order, changed, ...state } = changes
  if (previous?.revision !== baseRevision) return
  const byId = new Map(previous.entries.map((e) => [e.id, e]))
  for (const entry of changed) byId.set(entry.id, entry)
  const entries: Entry[] = []
  for (const id of order) {
    const record = byId.get(id)
    if (!record) return
    entries.push(record)
  }
  return { ...state, entries }
}
