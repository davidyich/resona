import { objectLabels, topicName, type Entry, type Topic } from './domain'
import { builtInTopicTypes, maxCustomType, normalizeTopicText, topicTypeKey } from './objects'
import { t } from './i18n'

export const maxTypeDescription = 500
export type NewTopicType = { name: string; description: string }
export const topicColors = [
  'accent',
  'gray',
  'red',
  'orange',
  'amber',
  'green',
  'teal',
  'blue',
  'purple',
  'pink',
] as const
export type TopicStyle = {
  key: string
  name?: string
  description?: string
  icon: string
  color: (typeof topicColors)[number]
}
export type TopicTypeChange =
  | {
      kind: 'save'
      source?: string
      name?: string
      description?: string
      icon: string
      color: TopicStyle['color']
    }
  | { kind: 'merge'; source: string; target: string }
  | { kind: 'remove'; source: string }

const defaultIcons = {
  person: 'User',
  project: 'Folder',
  term: 'Tag',
  fact: 'Quote',
  task: 'ListTodo',
  file: 'FileText',
  link: 'Link2',
  custom: 'Shapes',
}
export function defaultTopicIcon(key: string) {
  return builtInTopicTypes.find((type) => type === key)
    ? defaultIcons[key as Topic['type']]
    : defaultIcons.custom
}

function customKey(name: string) {
  return topicTypeKey({ type: 'custom', customType: name })
}

// Renaming keeps the choice. A merge keeps the destination's own setting.
export function remapAnalysisTypes(keys: string[], change: TopicTypeChange) {
  const { source } = change
  if (!source?.startsWith('custom:') || !keys.includes(source)) return keys
  if (change.kind !== 'save' || !change.name) return keys.filter((key) => key !== source)
  const target = customKey(change.name)
  return [...new Set(keys.map((key) => (key === source ? target : key)))]
}
function validStyle(style: TopicStyle) {
  return (
    !!style &&
    (style.description === undefined ||
      (typeof style.description === 'string' && style.description.length <= maxTypeDescription)) &&
    typeof style.icon === 'string' &&
    /^[A-Za-z][A-Za-z0-9]{0,63}$/.test(style.icon) &&
    topicColors.includes(style.color) &&
    (style.name === undefined
      ? builtInTopicTypes.some((type) => type === style.key)
      : typeof style.name === 'string' &&
        !!style.name.trim() &&
        style.name.length <= maxCustomType &&
        style.key === customKey(style.name))
  )
}
export function validTopicStyles(styles: unknown): styles is TopicStyle[] {
  return (
    Array.isArray(styles) &&
    styles.every(validStyle) &&
    new Set(styles.map((style) => style.key)).size === styles.length
  )
}

export type CatalogType = { key: string; label: string; count: number; pending: number }
export function typeCatalog(entries: Entry[], styles: TopicStyle[]) {
  const types = new Map<string, CatalogType>()
  function add(key: string, label: string) {
    if (!types.has(key)) types.set(key, { key, label, count: 0, pending: 0 })
    return types.get(key)!
  }
  for (const key of builtInTopicTypes) add(key, objectLabels[key])
  for (const style of styles) if (style.name) add(style.key, style.name)
  for (const entry of entries) {
    if (entry.deleted) continue
    for (const topic of entry.objects)
      add(topicTypeKey(topic), topic.customType ?? objectLabels[topic.type]).count++
    for (const topic of entry.suggestions ?? [])
      add(topicTypeKey(topic), topic.customType ?? objectLabels[topic.type]).pending++
  }
  return [...types.values()].filter((item) => item.key !== 'fact' || item.count + item.pending)
}

// Tasks, files and web links have dedicated fields and behavior. Reclassifying
// them as ordinary objects would discard a schedule, attachment or URL.
export function canReclassify(key: string) {
  return key.startsWith('custom:') || ['person', 'project', 'term', 'fact'].includes(key)
}

export function nameIssue(name: string, types: CatalogType[], source?: string) {
  const value = normalizeTopicText(name)
  if (!value || name.length > maxCustomType) return t('Введите название типа.', 'Enter a type name.')
  if (
    types.some(
      ({ key, label }) =>
        key !== source &&
        (normalizeTopicText(label) === value ||
          (!key.startsWith('custom:') &&
            normalizeTopicText(topicName(key as Topic['type'])) === value)),
    )
  )
    return t('Тип с таким названием уже есть.', 'A type with this name already exists.')
}

export function planTopicTypeChange(entries: Entry[], styles: TopicStyle[], change: TopicTypeChange) {
  const types = typeCatalog(entries, styles)
  const source = types.find((type) => type.key === change.source)
  const invalid = () =>
    Error(t('Проверьте выбранные типы объектов.', 'Check the selected object types.'))
  if (!source && (change.source !== undefined || change.kind !== 'save')) throw invalid()
  let next = styles
  let destination: Pick<Topic, 'type' | 'customType'> | undefined
  if (change.kind === 'save') {
    const custom = !source || source.key.startsWith('custom:')
    const name = custom ? change.name?.trim().replace(/\s+/gu, ' ') : undefined
    if (change.description !== undefined && typeof change.description !== 'string') throw invalid()
    const description = (
      change.description ?? styles.find((s) => s.key === change.source)?.description
    )?.trim()
    if (custom) {
      const issue = nameIssue(name ?? '', types, source?.key)
      if (issue && source?.label !== name) throw Error(issue)
      if (!name) throw invalid()
      if (!description) throw Error(t('Добавьте описание типа.', 'Add a type description.'))
      if (source && name !== source.label) destination = { type: 'custom', customType: name }
    }
    const style: TopicStyle = {
      key: name ? customKey(name) : source!.key,
      name,
      ...(description ? { description } : {}),
      icon: change.icon,
      color: change.color,
    }
    if (!validStyle(style)) throw invalid()
    next = styles.some((s) => s.key === change.source)
      ? styles.map((s) => (s.key === change.source ? style : s))
      : [...styles, style]
  } else if (change.kind === 'merge' && source) {
    const target = types.find((type) => type.key === change.target)
    if (!target || target === source || !canReclassify(source.key) || !canReclassify(target.key))
      throw invalid()
    destination = target.key.startsWith('custom:')
      ? { type: 'custom', customType: target.label }
      : { type: target.key as Topic['type'], customType: undefined }
    if (source.key.startsWith('custom:')) next = styles.filter((s) => s.key !== source.key)
  } else if (
    change.kind === 'remove' &&
    source?.key.startsWith('custom:') &&
    !source.count &&
    !source.pending
  ) {
    next = styles.filter((s) => s.key !== source.key)
  } else throw invalid()

  const changes: { before: Entry; after: Entry }[] = []
  if (destination && source) {
    const affected = (topic: Topic) => topicTypeKey(topic) === source.key
    const replace = (topic: Topic): Topic => (affected(topic) ? { ...topic, ...destination } : topic)
    for (const before of entries) {
      if (before.deleted || (!before.objects.some(affected) && !before.suggestions?.some(affected)))
        continue
      const after = {
        ...before,
        updatedAt: Math.max(Date.now(), before.updatedAt + 1),
        objects: before.objects.map(replace),
        suggestions: before.suggestions?.map(replace),
      }
      changes.push({ before, after })
    }
  }
  return { styles: next, changes }
}
