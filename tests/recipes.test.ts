import { test } from 'node:test'
import assert from 'node:assert/strict'
import { defaults, entry, type Entry, type Settings } from '../desktop/domain'
import {
  recipeReferences,
  recipeWindow,
  validRecipes,
  remapRecipeTypes,
  type Recipe,
} from '../desktop/recipe-config'
import { Recipes } from '../desktop/recipes'
import { previewSettings } from '../desktop/test-workspace'

const at = (day: number, hour = 12) => +new Date(2026, 11, day, hour)
const recipe = (patch: Partial<Recipe> = {}): Recipe => ({
  id: crypto.randomUUID(),
  title: 'Weekly decisions',
  prompt: 'List decisions and source links',
  types: ['meeting', 'task'],
  range: 'relative',
  days: 7,
  from: '',
  to: '',
  repeat: 'weekly',
  time: '18:00',
  weekday: 5,
  since: at(1),
  ...patch,
})
const meeting = (day: number, title = 'Meeting'): Entry => ({
  ...entry('meeting', title, ''),
  status: 'ready',
  createdAt: at(day),
  notes: title,
})
function storeFor(recipes: Recipe[], all: Entry[]) {
  return {
    prefs: {
      ...defaults,
      assistantEnabled: true,
      assistantProvider: 'openai',
      assistantModel: 'fixture',
      recipes,
      recipeRuns: {},
      keys: { openai: 'fixture', deepseek: '', polza: '', openrouter: '', token: '', passphrase: '' },
    } as Settings,
    all: () => all.slice(),
    put: (item: Entry) => {
      all.push(item)
      return item
    },
    settings(prefs: Settings) {
      this.prefs = prefs
    },
    attachment: () => undefined,
  }
}
const job = (store: ReturnType<typeof storeFor>) =>
  new Recipes(
    store,
    () => {},
    () => {},
  )

test('Recipe date/type queries use the current library, deduplicate linked objects, and exclude dictations and recipe outputs', () => {
  const task = { id: crypto.randomUUID(), type: 'task' as const, title: 'Review', at: 0 }
  const older = { ...meeting(1), objects: [task] }
  const current = { ...meeting(18), objectLinks: [{ topicId: task.id, at: 0 }] }
  const recent = {
    ...meeting(17),
    objects: [{ id: crypto.randomUUID(), type: 'person' as const, title: 'Sam', at: 0 }],
  }
  const all = [
    older,
    current,
    recent,
    { ...meeting(18), kind: 'dictation' as const },
    { ...meeting(18), recipeId: 'generated' },
    { ...meeting(18), deleted: true },
  ]
  const rule = recipe({ types: ['meeting', 'task'], days: 2 })
  assert.deepEqual(recipeReferences(all, rule, at(18, 18)), [
    { entryId: current.id },
    { entryId: older.id, topicId: task.id },
    { entryId: recent.id },
  ])
  const fixed = recipe({ range: 'fixed', repeat: 'manual', from: '2026-12-17', to: '2026-12-17' })
  assert.deepEqual(recipeWindow(fixed, at(18)), { start: at(17, 0), end: at(18, 0) - 1 })
  assert.deepEqual(recipeReferences(all, fixed, at(18)), [{ entryId: recent.id }])
  assert(validRecipes([rule, fixed]))
  assert(!validRecipes([fixed, { ...fixed }]))
  assert(!validRecipes([{ ...fixed, from: '2026-02-31' }]))
  assert(!validRecipes([{ ...fixed, repeat: 'daily' }]))
  const removed = remapRecipeTypes([recipe({ types: ['custom:client'] })], {
    kind: 'remove',
    source: 'custom:client',
  })
  assert.equal(removed[0].repeat, 'manual')
  assert.deepEqual(removed[0].types, ['custom:client'])
  assert(validRecipes(removed))
})

test('Weekly and daily recipes run once per due period across restart, deleted result, and missed days', async (t) => {
  const all = [meeting(11), meeting(18)]
  const weekly = recipe(),
    daily = recipe({ title: 'Daily', repeat: 'daily', days: 1 })
  const store = storeFor([weekly, daily], all)
  let requests = 0
  t.mock.method(globalThis, 'fetch', async () => {
    requests++
    return Response.json({ choices: [{ message: { content: '# Result\n\nDocument' } }] })
  })
  const service = job(store)
  await Promise.all([service.tick(at(11, 19)), service.tick(at(11, 19))])
  assert.equal(requests, 2)
  const first = all.filter((e) => e.recipeId)
  assert.equal(first.length, 2)
  assert(first.every((e) => e.kind === 'note' && e.notes.startsWith('# Result') && e.recipeRunKey))
  all.splice(2)
  await job(store).tick(at(11, 20))
  assert.equal(requests, 2)
  await job(store).tick(at(18, 20))
  assert.equal(requests, 4)
  assert.equal(all.filter((e) => e.recipeId).length, 2)
  assert.equal(store.prefs.recipeRuns[weekly.id], weekly.id + '/weekly/2026-12-18')
  const preview = previewSettings(store.prefs)
  assert(preview.recipes.every((r) => r.repeat === 'manual'))
  assert.deepEqual(preview.recipeRuns, {})
})

test('Manual recipes read all 70 matching sources in batches without following links outside the date/type filter', async (t) => {
  const outside = meeting(1, 'Outside period')
  const all: Entry[] = Array.from({ length: 70 }, (_, i) => ({
    ...meeting(18, 'Source ' + i),
    summarySources: [outside.id],
  }))
  all.push(outside)
  const rule = recipe({ repeat: 'manual', days: 1, types: ['meeting'] })
  const store = storeFor([rule], all)
  const inputs: { sources?: { id: string }[]; parts?: string[] }[] = []
  t.mock.method(globalThis, 'fetch', async (_url: string, options: RequestInit) => {
    inputs.push(JSON.parse(JSON.parse(String(options.body)).messages[1].content))
    return Response.json({ choices: [{ message: { content: '## Decisions\n\nReady' } }] })
  })
  const id = await job(store).run(rule.id, at(18, 18))
  assert.equal(inputs.length, 4)
  const ids = inputs.flatMap((i) => i.sources?.map((s) => s.id) ?? [])
  assert.equal(new Set(ids).size, 70)
  assert(!ids.includes(outside.id))
  assert.equal(all.find((e) => e.id === id)?.summarySources?.length, 70)
  assert.deepEqual(store.prefs.recipeRuns, {})
})

test('Cancelled recipes cannot write a note or start the next scheduled recipe', async (t) => {
  const store = storeFor([recipe(), recipe()], [meeting(18)])
  let requests = 0,
    release: (() => void) | undefined
  t.mock.method(globalThis, 'fetch', async () => {
    requests++
    await new Promise<void>((resolve) => {
      release = resolve
    })
    return Response.json({ choices: [{ message: { content: 'Must not save' } }] })
  })
  const service = job(store)
  const pending = service.tick(at(18, 19))
  assert(service.busy)
  service.cancel()
  release!()
  await pending
  assert.equal(requests, 1)
  assert.equal(store.all().length, 1)
  assert.deepEqual(store.prefs.recipeRuns, {})
})

test('A synced assistant opt-out rejects an in-flight recipe result', async (t) => {
  const rule = recipe({ repeat: 'manual' })
  const store = storeFor([rule], [meeting(18)])
  let release: (() => void) | undefined
  t.mock.method(globalThis, 'fetch', async () => {
    await new Promise<void>((resolve) => {
      release = resolve
    })
    return Response.json({ choices: [{ message: { content: 'Must not save' } }] })
  })
  const pending = job(store).run(rule.id, at(18, 19))
  store.settings({ ...store.prefs, assistantEnabled: false })
  release!()
  await assert.rejects(pending)
  assert.equal(store.all().length, 1)
})
