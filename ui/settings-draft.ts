import type { Preferences } from '../desktop/domain'

// Keep the user's unsaved edits while applying settings received in the background.
// A provider's model and effort can change independently of the other providers.
function reconcile(previous: unknown, draft: unknown, saved: unknown): unknown {
  if (JSON.stringify(previous) === JSON.stringify(saved)) return draft
  if (JSON.stringify(previous) === JSON.stringify(draft)) return saved
  if (
    previous &&
    draft &&
    saved &&
    typeof previous === 'object' &&
    typeof draft === 'object' &&
    typeof saved === 'object' &&
    !Array.isArray(saved)
  ) {
    const next = { ...draft } as Record<string, unknown>
    for (const key of new Set([...Object.keys(previous), ...Object.keys(saved)])) {
      const value = reconcile(
        Reflect.get(previous, key),
        Reflect.get(draft, key),
        Reflect.get(saved, key),
      )
      if (value === undefined) delete next[key]
      else next[key] = value
    }
    return next
  }
  return draft
}

export function refreshSettings(
  previous: Preferences,
  draft: Preferences,
  saved: Preferences,
): Preferences {
  const next = reconcile(previous, draft, saved) as Preferences
  if (next === draft || next === saved) return next
  return { ...next, assistantModel: next.assistantModels[next.assistantProvider] }
}

export function settingsChanges(
  saved: Partial<Preferences>,
  draft: Partial<Preferences>,
): Partial<Preferences> {
  return Object.fromEntries(
    Object.entries(draft).filter(
      ([key, value]) => JSON.stringify(value) !== JSON.stringify(saved[key as keyof Preferences]),
    ),
  )
}
