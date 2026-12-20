import type { AssistantReference, Entry, Settings } from './domain'
import type { TopicTypeChange } from './topic-types'
import { objectLabels } from './domain'
import { maxCustomType, normalizeTopicText, topicTypeKey } from './objects'

export const recipeTypes = ['meeting', 'note', ...Object.keys(objectLabels)]
export type Recipe = {
  id: string
  title: string
  prompt: string
  types: string[]
  range: 'relative' | 'fixed'
  days: number
  from: string
  to: string
  repeat: 'manual' | 'daily' | 'weekly'
  time: string
  weekday: number
  since: number
}
export function recipeSettingsChanged(previous: Settings, current: Settings) {
  return (
    previous.assistantEnabled !== current.assistantEnabled ||
    previous.assistantProvider !== current.assistantProvider ||
    previous.assistantModel !== current.assistantModel ||
    previous.keys[previous.assistantProvider] !== current.keys[current.assistantProvider] ||
    JSON.stringify(previous.assistantEffort) !== JSON.stringify(current.assistantEffort) ||
    JSON.stringify(previous.recipes) !== JSON.stringify(current.recipes)
  )
}
export function remapRecipeTypes(recipes: Recipe[], change: TopicTypeChange): Recipe[] {
  const { source } = change
  if (!source) return recipes
  const target =
    change.kind === 'merge'
      ? change.target
      : change.kind === 'save' && change.name
        ? topicTypeKey({ type: 'custom', customType: change.name })
        : undefined
  return recipes.map((recipe) => {
    if (!recipe.types.includes(source)) return recipe
    if (target)
      return {
        ...recipe,
        types: [...new Set(recipe.types.map((type) => (type === source ? target : type)))],
      }
    if (change.kind !== 'remove') return recipe
    const remaining = recipe.types.filter((type) => type !== source)
    // Keep an orphan filter visible for repair, with its instruction intact and automation stopped.
    return remaining.length ? { ...recipe, types: remaining } : { ...recipe, repeat: 'manual' }
  })
}
const date = (value: string) => {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return false
  const parsed = new Date(value + 'T00:00:00')
  return (
    parsed.getFullYear() === Number(value.slice(0, 4)) &&
    parsed.getMonth() + 1 === Number(value.slice(5, 7)) &&
    parsed.getDate() === Number(value.slice(8, 10))
  )
}
export function validRecipes(value: unknown): value is Recipe[] {
  return (
    Array.isArray(value) &&
    value.length <= 50 &&
    new Set(value.map((r) => r?.id)).size === value.length &&
    value.every(
      (r) =>
        r &&
        typeof r.id === 'string' &&
        /^[a-f\d]{8}-(?:[a-f\d]{4}-){3}[a-f\d]{12}$/i.test(r.id) &&
        typeof r.title === 'string' &&
        r.title.trim() &&
        r.title.length <= 120 &&
        typeof r.prompt === 'string' &&
        r.prompt.trim() &&
        r.prompt.length <= 6000 &&
        Array.isArray(r.types) &&
        r.types.length > 0 &&
        r.types.length <= 200 &&
        r.types.every(
          (type: unknown) =>
            typeof type === 'string' &&
            (recipeTypes.includes(type) ||
              (type.startsWith('custom:') &&
                type.length > 7 &&
                type.length <= maxCustomType + 7 &&
                normalizeTopicText(type) === type)),
        ) &&
        ['relative', 'fixed'].includes(r.range) &&
        Number.isInteger(r.days) &&
        r.days >= 1 &&
        r.days <= 366 &&
        typeof r.from === 'string' &&
        typeof r.to === 'string' &&
        (r.range !== 'fixed' || (date(r.from) && date(r.to) && r.from <= r.to)) &&
        ['manual', 'daily', 'weekly'].includes(r.repeat) &&
        (r.repeat === 'manual' || r.range === 'relative') &&
        /^([01]\d|2[0-3]):[0-5]\d$/.test(r.time) &&
        Number.isInteger(r.weekday) &&
        r.weekday >= 0 &&
        r.weekday <= 6 &&
        Number.isSafeInteger(r.since) &&
        r.since >= 0,
    )
  )
}
export function recipeWindow(recipe: Recipe, now: number) {
  if (recipe.range === 'fixed') {
    const end = new Date(recipe.to + 'T00:00:00')
    end.setDate(end.getDate() + 1)
    return { start: +new Date(recipe.from + 'T00:00:00'), end: +end - 1 }
  }
  const start = new Date(now)
  start.setHours(0, 0, 0, 0)
  start.setDate(start.getDate() - recipe.days + 1)
  return { start: +start, end: now }
}
export function recipeReferences(all: Entry[], recipe: Recipe, now: number): AssistantReference[] {
  const { start, end } = recipeWindow(recipe, now)
  const available = all.filter(
    (e) => !e.deleted && e.kind !== 'dictation' && e.status === 'ready' && !e.recipeId,
  )
  const objects = new Map(
    available.flatMap((e) =>
      e.objects.map(
        (o) => [o.id, { entryId: e.id, topicId: o.id, type: o.type, key: topicTypeKey(o) }] as const,
      ),
    ),
  )
  const selected = available.flatMap((e) => {
    if (e.createdAt < start || e.createdAt > end) return []
    const refs: AssistantReference[] =
      !e.objectRecord && recipe.types.includes(e.kind) ? [{ entryId: e.id }] : []
    for (const o of e.objects)
      if (recipe.types.includes(o.type) || recipe.types.includes(topicTypeKey(o)))
        refs.push({ entryId: e.id, topicId: o.id })
    for (const link of e.objectLinks ?? []) {
      const object = objects.get(link.topicId)
      if (object && (recipe.types.includes(object.type) || recipe.types.includes(object.key)))
        refs.push({ entryId: object.entryId, topicId: object.topicId })
    }
    return refs
  })
  return [...new Map(selected.map((ref) => [JSON.stringify(ref), ref])).values()]
}
