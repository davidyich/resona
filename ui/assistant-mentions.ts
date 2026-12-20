import { objectLabels, type AssistantReference, type Snapshot } from '../desktop/domain'
import { topicEnabled } from '../desktop/objects'
import { supportsContextText } from '../desktop/materials'
import { t } from '../desktop/i18n'
import { summaryLabel } from './entry-label'

export function assistantAvailable({ prefs, keys }: Snapshot) {
  return !!(prefs.assistantEnabled && keys[prefs.assistantProvider] && prefs.assistantModel.trim())
}

export type Mention = AssistantReference & {
  title: string
  detail: string
  date: string
  dayKey: string
  search: string
  kind: 'meeting' | 'note' | 'summary' | 'object' | 'file'
}
export function mentionKey(row: AssistantReference) {
  return JSON.stringify([row.entryId, row.topicId])
}
const normalize = (value: string) => value.normalize('NFKC').toLowerCase().replaceAll('ё', 'е').trim()
export function mentionOptions(s: Pick<Snapshot, 'entries' | 'prefs'>): Mention[] {
  const language = s.prefs.uiLanguage === 'ru' ? 'ru-RU' : 'en-US'
  const local = new Intl.DateTimeFormat(language, { day: '2-digit', month: '2-digit', year: 'numeric' })
  const spelled = new Intl.DateTimeFormat(language, { day: 'numeric', month: 'long', year: 'numeric' })
  const pad = (n: number) => String(n).padStart(2, '0')
  const rows: Mention[] = []
  for (const entry of s.entries) {
    if (entry.deleted || entry.status !== 'ready' || entry.kind === 'dictation') continue
    const d = new Date(entry.createdAt)
    const date = local.format(d)
    const dayKey = [d.getFullYear(), pad(d.getMonth() + 1), pad(d.getDate())].join('-')
    const dates = [
      date,
      spelled.format(d),
      dayKey,
      [pad(d.getDate()), pad(d.getMonth() + 1), d.getFullYear()].join('.'),
    ].join(' ')
    const entryId = entry.id
    if (!entry.objectRecord)
      rows.push({
        entryId,
        title: entry.title,
        kind: entry.dayKey ? 'summary' : entry.kind,
        date,
        dayKey,
        detail: entry.dayKey
          ? summaryLabel(entry)
          : entry.kind === 'meeting'
            ? t('Встреча', 'Meeting')
            : t('Заметка', 'Note'),
        search: normalize([entry.title, dates].join(' ')),
      })
    for (const topic of entry.objects) {
      if (!topicEnabled(s.prefs, topic)) continue
      const title = topic.file?.name || topic.title
      const label = topic.file
        ? supportsContextText(topic.file)
          ? t('Текст файла', 'File text')
          : t('Сведения о файле', 'File details')
        : topic.customType || objectLabels[topic.type]
      rows.push({
        entryId,
        topicId: topic.id,
        title,
        kind: topic.file ? 'file' : 'object',
        date,
        dayKey,
        detail: entry.objectRecord ? label : label + ' · ' + entry.title,
        search: normalize([title, topic.title, ...(topic.aliases ?? []), dates].join(' ')),
      })
    }
  }
  return rows
}

export function matchMentions(rows: Mention[], references: AssistantReference[], query: string) {
  const needle = normalize(query)
  const excluded = new Set(references.map(mentionKey))
  const matches: Mention[] = []
  for (const row of rows) {
    if (!row.search.includes(needle) || excluded.has(mentionKey(row))) continue
    matches.push(row)
    if (matches.length === 50) break
  }
  return matches
}
