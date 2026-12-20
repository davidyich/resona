import { test } from 'node:test'
import assert from 'node:assert/strict'
import { defaults, entry, type Entry, type Period, type Settings } from '../desktop/domain'
import { Summaries, duePeriod, validateSchedules } from '../desktop/summaries'
import { analysisOptions } from '../desktop/analysis'
import { summaryMaterials } from '../desktop/summary-materials'

const at = (day: number, hour: number) => +new Date(2026, 11, day, hour)
const schedule = {
  ...defaults.schedules.weekly,
  enabled: true,
  since: at(2, 9),
  time: '18:00',
  model: 'gpt-5.1',
}
const prefs: Settings = {
  ...defaults,
  effort: { ...defaults.effort, openai: 'low' },
  schedules: { daily: schedule, weekly: schedule },
  keys: { openai: 'fixture', deepseek: '', polza: '', openrouter: '', token: '', passphrase: '' },
}
test('Local periods catch up the last due slot without sending anything before enrollment', () => {
  assert.equal(duePeriod('daily', schedule, at(2, 10)), undefined)
  assert.equal(duePeriod('weekly', schedule, at(4, 17)), undefined)
  assert.deepEqual(duePeriod('weekly', schedule, at(14, 12)), {
    key: 'weekly/2026-12-11',
    day: '2026-12-11',
    start: at(5, 0),
    end: at(11, 18),
  })
  assert.equal(duePeriod('daily', schedule, at(14, 12))?.day, '2026-12-13')
  assert.equal(duePeriod('daily', schedule, at(14, 18))?.day, '2026-12-14')
  assert.equal(duePeriod('daily', { ...schedule, enabled: false }, at(14, 18)), undefined)
  assert.throws(() =>
    validateSchedules({
      ...prefs,
      schedules: { ...prefs.schedules, daily: { ...schedule, time: '26:00' } },
    }),
  )
  assert.throws(() => validateSchedules({ ...prefs, keys: { ...prefs.keys, openai: '' } }))
  assert.doesNotThrow(() => validateSchedules(prefs))
})
test('Reasoning options are scoped by model and provider', () => {
  assert.deepEqual(analysisOptions(prefs), {})
  assert.deepEqual(
    analysisOptions({ ...prefs, provider: 'deepseek', effort: { ...prefs.effort, deepseek: 'none' } }),
    { thinking: { type: 'disabled' } },
  )
  assert.deepEqual(
    analysisOptions({
      ...prefs,
      provider: 'openrouter',
      effort: { ...prefs.effort, openrouter: 'low' },
    }),
    { reasoning: { effort: 'low' } },
  )
})
test('Daily/weekly jobs are serialized, skip dictations, and stay complete across retries and removal', async (t) => {
  const all: Entry[] = []
  const runs = new Map<Period, string>()
  const store = {
    prefs,
    all: () => all.slice(),
    put: (e: Entry) => {
      all.push(e)
      return e
    },
    lastDigest: (p: Period) => runs.get(p),
    completeDigest: (p: Period, key: string) => runs.set(p, key),
  }
  const inputs: string[] = []
  let fail = true
  t.mock.method(globalThis, 'fetch', async (_url: string, options: RequestInit) => {
    inputs.push(String(options.body))
    if (fail) {
      fail = false
      return new Response('', { status: 429 })
    }
    return Response.json({ choices: [{ message: { content: 'Done' } }] })
  })
  const make = () =>
    new Summaries(
      store,
      () => {},
      () => {},
    )
  const job = make()
  await job.tick(at(11, 18))
  assert.equal(inputs.length, 0)
  for (const [day, kind, note] of [
    [11, 'meeting', 'Friday'],
    [7, 'meeting', 'Monday'],
    [11, 'dictation', 'Private'],
    [11, 'note', 'Private'],
  ] as const)
    all.push({ ...entry(kind, 'Test', ''), createdAt: at(day, 8), status: 'ready', notes: note })
  await Promise.all([job.tick(at(11, 19)), job.tick(at(11, 19))])
  assert.equal(runs.size, 1)
  await job.tick(at(11, 19) + 60000)
  assert.equal(inputs.length, 2)
  await job.tick(at(11, 20))
  assert.equal(runs.size, 2)
  assert.ok(
    inputs.every(
      (s) =>
        s.includes('Friday') &&
        !s.includes('Private') &&
        JSON.parse(s).model === 'gpt-5.1' &&
        JSON.parse(s).reasoning_effort === 'low',
    ),
  )
  assert.deepEqual(
    inputs.map((s) => s.includes('Monday')),
    [false, true, false],
  )
  assert.equal(all.filter((e) => e.digestKey).length, 2)
  all.pop()
  await make().tick(at(11, 21))
  assert.equal(inputs.length, 3)
})

test('Scheduled summaries and chat send independent effort values to the same provider', async (t) => {
  const { ask } = await import('../desktop/assistant')
  const { LibraryIndex } = await import('../desktop/retrieval')
  const configured: Settings = {
    ...prefs,
    assistantEnabled: true,
    assistantProvider: 'openai',
    assistantModel: 'gpt-5.1',
    assistantEffort: { ...defaults.assistantEffort, openai: 'high' },
    schedules: { daily: { ...schedule, effort: 'medium' }, weekly: defaults.schedules.weekly },
  }
  validateSchedules(configured)
  const meeting = {
    ...entry('meeting', 'Friday', ''),
    status: 'ready' as const,
    createdAt: at(11, 12),
    notes: 'Friday',
  }
  const notes: Entry[] = []
  const sent: string[] = []
  t.mock.method(globalThis, 'fetch', async (_url: string, init: RequestInit) => {
    sent.push(JSON.parse(String(init.body)).reasoning_effort)
    return Response.json({
      choices: [{ message: { content: sent.length === 1 ? 'Daily' : '{"answer":"OK"}' } }],
    })
  })
  const job = new Summaries(
    {
      prefs: configured,
      all: () => [meeting],
      put: (note) => {
        notes.push(note)
        return note
      },
      lastDigest: () => undefined,
      completeDigest: () => {},
    },
    () => {},
    () => {},
  )
  await job.tick(at(11, 19))
  await ask(new LibraryIndex(), [meeting], configured, 'Friday', [])
  assert.deepEqual(sent, ['medium', 'high'])
  assert.deepEqual(notes[0].summarySources, [meeting.id])
  assert.equal(configured.effort.openai, 'low')
})

test('Weekly reports propose only new tasks and retain file/link references for the period', async (t) => {
  const task = (title: string) => ({ id: crypto.randomUUID(), type: 'task' as const, at: 0, title })
  const file = { id: crypto.randomUUID(), type: 'file' as const, at: 0, title: 'Brief.md' }
  const done = { ...task('Send proposal'), done: true }
  const pending = task('Review copy')
  const all: Entry[] = [
    {
      ...entry('meeting', 'Friday', ''),
      status: 'ready',
      createdAt: at(11, 12),
      notes: 'Send proposal. Review copy. Publish prototype.',
      objects: [done, file],
      suggestions: [pending],
    },
  ]
  const store = {
    prefs: { ...prefs, schedules: { daily: defaults.schedules.daily, weekly: schedule } },
    all: () => all.slice(),
    put: (e: Entry) => {
      all.push(e)
      return e
    },
    lastDigest: () => undefined,
    completeDigest: () => {},
  }
  t.mock.method(globalThis, 'fetch', async (_url: string, init: RequestInit) => {
    const sent = JSON.parse(JSON.parse(String(init.body)).messages[1].content)
    assert.deepEqual(
      sent.existingTasks.map((task: { title: string }) => task.title),
      ['Send proposal', 'Review copy'],
    )
    return Response.json({
      choices: [
        {
          message: {
            content: JSON.stringify({
              notes: '## Decisions\nSend proposal. Review copy. Publish prototype.',
              tasks: [
                { title: 'Send proposal', quote: 'Send proposal' },
                { title: 'Review copy', quote: 'Review copy' },
                { title: 'Publish prototype', quote: 'Publish prototype' },
                { title: 'Invented task', quote: 'Not present' },
              ],
            }),
          },
        },
      ],
    })
  })
  await new Summaries(
    store,
    () => {},
    () => {},
  ).tick(at(11, 19))
  assert.deepEqual(
    all[1].suggestions?.map((o) => o.title),
    ['Publish prototype'],
  )
  assert.match(all[1].notes, new RegExp('#resona-object-' + file.id))
  assert.equal(all[1].objects.length, 0)
  const linked = {
    ...entry('note', 'Links', ''),
    status: 'ready' as const,
    objectLinks: [{ topicId: file.id, at: 0 }],
    notes: 'See https://example.com/brief.',
  }
  const materials = summaryMaterials([linked, linked], all)
  assert.equal(materials.match(/#resona-object-/g)?.length, 1)
  assert.equal(materials.match(/https:\/\/example.com\/brief/g)?.length, 1)
  const website = {
    id: crypto.randomUUID(),
    type: 'link' as const,
    title: 'Brief',
    url: 'https://example.com/brief',
    at: 0,
  }
  const withObject = { ...linked, objects: [website] }
  const deduplicated = summaryMaterials(
    [linked, withObject, { ...withObject, objects: [{ ...website, id: crypto.randomUUID() }] }],
    all,
  )
  assert.equal(deduplicated.match(/#resona-object-/g)?.length, 2)
  assert(!deduplicated.includes('https://example.com/brief'))
})
