import type { Entry } from '../desktop/domain'

export type RecordingFilter = 'all' | 'meeting' | 'note' | 'summaries'

export function recordingFilters(entries: Entry[]): RecordingFilter[] {
  const kinds = new Set(
    entries
      .filter((entry) => !entry.deleted && !entry.objectRecord && entry.kind !== 'dictation')
      .map((entry) => (entry.dayKey ? 'summaries' : entry.kind)),
  )
  const filters = (['meeting', 'note', 'summaries'] as const).filter((kind) => kinds.has(kind))
  return filters.length > 1 ? ['all', ...filters] : filters
}

export function resolveRecordingFilter<T extends string>(
  page: T,
  filters: RecordingFilter[],
): T | RecordingFilter {
  if (
    !['all', 'meeting', 'note', 'summaries'].includes(page) ||
    filters.includes(page as RecordingFilter)
  )
    return page
  return filters[0] ?? 'all'
}

export function hasSearchableRecordings(entries: Entry[]) {
  return entries.some((entry) => !entry.deleted && !entry.objectRecord)
}
