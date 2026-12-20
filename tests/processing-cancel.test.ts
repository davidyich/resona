import { test, type TestContext } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { setImmediate as tick } from 'node:timers/promises'
import { Jobs } from '../desktop/processing'
import { Vault } from '../desktop/vault'
import { entry, type Entry } from '../desktop/domain'
import { encode } from '../desktop/audio'
import { recognize } from '../desktop/recognize'
import { SpeechActivity } from '../speech/runtime'
import { Recognizer } from '../speech'
import type { SpeechDevice } from '../speech/backend'

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((done) => {
    resolve = done
  })
  return { promise, resolve }
}
const summary = (notes: string) =>
  Response.json({
    choices: [{ message: { content: JSON.stringify({ summary: notes, objects: [] }) } }],
  })

async function fixture(t: TestContext) {
  const root = mkdtempSync(join(tmpdir(), 'resona-processing-cancel-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const vault = await Vault.open(join(root, 'library'), {
    isAsyncEncryptionAvailable: async () => true,
    encryptStringAsync: async (s) => Buffer.from(s),
    decryptStringAsync: async (b) => ({ result: b.toString(), shouldReEncrypt: false }),
  })
  vault.settings({
    ...vault.prefs,
    silence: false,
    separate: false,
    autoIndex: false,
    meeting: 'openai',
    keys: { ...vault.prefs.keys, openai: 'fixture' },
  })
  const pcm = Buffer.alloc(32000)
  for (let at = 0; at < pcm.length; at += 2) pcm.writeInt16LE(10000 * Math.sin(at / 30), at)
  const audio = await encode(pcm)
  const add = (ready = false) => {
    const item: Entry = {
      ...entry('meeting', 'Recording', 'fixture'),
      duration: 1000,
      status: ready ? 'ready' : 'pending',
      notes: 'Saved manual notes',
      recordingNotes: 'Recording guidance',
      tracks: [{ name: 'mic-000000.flac', channel: 'mic', start: 0, samples: 16000 }],
      segments: ready ? [{ channel: 'mic', start: 0, end: 1000, text: 'Previous transcript' }] : [],
    }
    vault.put(item)
    vault.audio(item.id, item.tracks[0].name, audio)
    return item
  }
  const notices: string[] = []
  const states: { transcribing: string[]; analyzing: string[] }[] = []
  const jobs = new Jobs(
    vault,
    root,
    () => {
      states.push({ transcribing: [...jobs.transcribing], analyzing: [...jobs.analyzing] })
    },
    (text) => notices.push(text),
    () => {},
  )
  return { vault, jobs, add, notices, states, audio }
}

// A real Jobs -> recognize -> OpenAI request is kept pending until cancellation.
function pendingFetch(t: TestContext) {
  const started = deferred<AbortSignal>()
  t.mock.method(globalThis, 'fetch', async (_url: unknown, options: RequestInit) => {
    const signal = options.signal!
    started.resolve(signal)
    return new Promise<Response>((_resolve, reject) => {
      signal.addEventListener('abort', () => reject(signal.reason), { once: true })
    })
  })
  return started.promise
}

test(
  'Stopping an active transcription aborts the request and preserves audio and notes without an error',
  { timeout: 5000 },
  async (t) => {
    const { vault, jobs, add, notices, audio } = await fixture(t)
    const item = add()
    const started = pendingFetch(t)
    const run = jobs.enqueue(item.id)
    const signal = await started
    assert.equal(jobs.cancel(item.id, 'analyzing'), false)
    assert.equal(jobs.cancel(item.id, 'transcribing'), true)
    assert.equal(signal.aborted, true)
    assert.equal(await run, false)
    await tick()
    const now = vault.get(item.id)
    assert.equal(now.status, 'pending')
    assert.equal(now.message, undefined)
    assert.equal(now.notes, item.notes)
    assert.equal(now.recordingNotes, item.recordingNotes)
    assert.deepEqual(now.segments, [])
    assert.deepEqual(vault.audio(item.id, item.tracks[0].name), audio)
    assert.equal(jobs.busy, false)
    assert.deepEqual(jobs.progress, {})
    assert.deepEqual(notices, [])
    assert.equal(jobs.cancel(item.id, 'transcribing'), false)
  },
)

test(
  'A canceled queued item settles immediately and a retry is not cleared by its abandoned queue slot',
  { timeout: 5000 },
  async (t) => {
    const { vault, jobs, add } = await fixture(t)
    const first = add(),
      queued = add(true)
    const started = deferred<void>(),
      release = deferred<Response>()
    let calls = 0
    t.mock.method(globalThis, 'fetch', async () => {
      if (++calls === 1) {
        started.resolve()
        return release.promise
      }
      return Response.json({ text: 'Retried transcript' })
    })
    const blocking = jobs.enqueue(first.id)
    await started.promise
    const canceled = jobs.enqueue(queued.id)
    assert.equal(jobs.cancel(queued.id, 'transcribing'), true)
    assert.equal(await canceled, false)
    assert.equal(calls, 1)
    assert.equal(vault.get(queued.id).status, 'ready')
    assert.deepEqual(vault.get(queued.id).segments, queued.segments)
    const retry = jobs.enqueue(queued.id)
    release.resolve(Response.json({ text: 'First completed' }))
    assert.equal(await blocking, true)
    assert.equal(await retry, true)
    assert.equal(calls, 2)
    assert.equal(vault.get(queued.id).segments[0].text, 'Retried transcript')
    assert.equal(jobs.busy, false)
  },
)

test(
  'Late transcription responses after cancellation cannot replace an existing transcript or damage a retry',
  { timeout: 5000 },
  async (t) => {
    const { vault, jobs, add, notices } = await fixture(t)
    const item = add(true)
    const started = deferred<void>(),
      stale = deferred<Response>(),
      fresh = deferred<Response>(),
      retryStarted = deferred<void>()
    let calls = 0
    t.mock.method(globalThis, 'fetch', async () => {
      if (++calls === 1) {
        started.resolve()
        return stale.promise
      }
      retryStarted.resolve()
      return fresh.promise
    })
    const old = jobs.enqueue(item.id)
    await started.promise
    jobs.cancel(item.id, 'transcribing')
    assert.equal(vault.get(item.id).status, 'ready')
    assert.deepEqual(vault.get(item.id).segments, item.segments)
    const retry = jobs.enqueue(item.id)
    stale.resolve(Response.json({ text: 'Must not be saved' }))
    assert.equal(await old, false)
    await retryStarted.promise
    assert.equal(jobs.transcribing.has(item.id), true)
    assert.deepEqual(vault.get(item.id).segments, item.segments)
    fresh.resolve(Response.json({ text: 'New transcript' }))
    assert.equal(await retry, true)
    assert.equal(vault.get(item.id).segments[0].text, 'New transcript')
    assert.equal(vault.get(item.id).notes, item.notes)
    assert.equal(notices.length, 1)
    assert.match(notices[0], /Transcription complete|Расшифровка готова/)
  },
)

test(
  'Canceling analysis ignores a late provider response and does not clear a newer analysis',
  { timeout: 5000 },
  async (t) => {
    const { vault, jobs, add, notices } = await fixture(t)
    const item = add(true)
    const started = deferred<AbortSignal>(),
      stale = deferred<Response>(),
      fresh = deferred<Response>(),
      retryStarted = deferred<void>()
    let calls = 0
    t.mock.method(globalThis, 'fetch', async (_url: unknown, options: RequestInit) => {
      if (++calls === 1) {
        started.resolve(options.signal!)
        return stale.promise
      }
      retryStarted.resolve()
      return fresh.promise
    })
    const old = jobs.index(item.id)
    const signal = await started.promise
    assert.equal(jobs.cancel(item.id, 'analyzing'), true)
    assert.equal(signal.aborted, true)
    assert.equal(jobs.busy, false)
    const retry = jobs.index(item.id)
    await retryStarted.promise
    stale.resolve(summary('Old analysis must be discarded'))
    await old
    assert.equal(jobs.analyzing.has(item.id), true)
    assert.equal(vault.get(item.id).notes, item.notes)
    fresh.resolve(summary('Fresh summary'))
    await retry
    assert.match(vault.get(item.id).notes, /Fresh summary/)
    assert.equal(jobs.busy, false)
    assert.deepEqual(notices, [])
  },
)

test(
  'External import signals still abort transcription and analysis without a false notice',
  { timeout: 5000 },
  async (t) => {
    const { vault, jobs, add, notices } = await fixture(t)
    const item = add()
    const external = new AbortController()
    const started = pendingFetch(t)
    const run = jobs.transcribeImport(item.id, external.signal, () => {})
    const request = await started
    external.abort()
    await run
    assert.equal(request.aborted, true)
    assert.equal(vault.get(item.id).status, 'pending')
    assert.equal(jobs.busy, false)
    const existing = add(true)
    const secondExternal = new AbortController()
    const analysisStarted = pendingFetch(t)
    const analysis = jobs.index(existing.id, vault.prefs, secondExternal.signal)
    const analysisRequest = await analysisStarted
    secondExternal.abort()
    await analysis
    assert.equal(analysisRequest.aborted, true)
    assert.equal(vault.get(existing.id).notes, existing.notes)
    assert.equal(jobs.busy, false)
    assert.deepEqual(notices, [])
  },
)

test(
  'Stopping one import transcription skips its automatic analysis and leaves the external batch usable',
  { timeout: 5000 },
  async (t) => {
    const { vault, jobs, add, notices } = await fixture(t)
    vault.settings({ ...vault.prefs, autoIndex: true })
    const first = add(),
      second = add()
    const external = new AbortController()
    const stages: string[] = []
    const started = pendingFetch(t)
    const canceled = jobs.transcribeImport(first.id, external.signal, (phase) => stages.push(phase))
    await started
    jobs.cancel(first.id, 'transcribing')
    await canceled
    assert.equal(external.signal.aborted, false)
    assert.deepEqual(stages, ['transcribing'])
    assert.equal(vault.get(first.id).status, 'pending')
    t.mock.method(globalThis, 'fetch', async (url: string) =>
      url.includes('/audio/') ? Response.json({ text: 'Second recording' }) : summary('Second summary'),
    )
    await jobs.transcribeImport(second.id, external.signal, (phase) => stages.push(phase))
    assert.deepEqual(stages, ['transcribing', 'transcribing', 'analyzing'])
    assert.equal(vault.get(second.id).status, 'ready')
    assert.match(vault.get(second.id).notes, /Second summary/)
    assert.deepEqual(notices, [])
  },
)

test(
  'Automatic analysis starts after transcription leaves the active set and can be stopped independently',
  { timeout: 5000 },
  async (t) => {
    const { vault, jobs, add, notices, states } = await fixture(t)
    vault.settings({ ...vault.prefs, autoIndex: true })
    const item = add()
    const analyzing = deferred<AbortSignal>()
    t.mock.method(globalThis, 'fetch', async (url: string, options: RequestInit) => {
      if (url.includes('/audio/')) return Response.json({ text: 'Completed transcription' })
      analyzing.resolve(options.signal!)
      return new Promise<Response>((_resolve, reject) => {
        options.signal!.addEventListener('abort', () => reject(options.signal!.reason), { once: true })
      })
    })
    await jobs.enqueue(item.id)
    const signal = await analyzing.promise
    assert.equal(jobs.transcribing.has(item.id), false)
    assert.equal(jobs.analyzing.has(item.id), true)
    assert(
      states.every(
        (state) => !state.transcribing.includes(item.id) || !state.analyzing.includes(item.id),
      ),
    )
    jobs.cancel(item.id, 'analyzing')
    await tick()
    assert.equal(signal.aborted, true)
    assert.equal(vault.get(item.id).status, 'ready')
    assert.equal(vault.get(item.id).segments[0].text, 'Completed transcription')
    assert.equal(vault.get(item.id).notes, item.notes)
    assert.equal(jobs.busy, false)
    assert.equal(notices.length, 1)
  },
)

test(
  'Starting a new transcription aborts an obsolete analysis of the same recording',
  { timeout: 5000 },
  async (t) => {
    const { vault, jobs, add, notices } = await fixture(t)
    const item = add(true)
    const started = pendingFetch(t)
    const old = jobs.index(item.id)
    const analysisSignal = await started
    t.mock.method(globalThis, 'fetch', async () => Response.json({ text: 'Updated transcript' }))
    await jobs.enqueue(item.id)
    await old
    assert.equal(analysisSignal.aborted, true)
    assert.equal(vault.get(item.id).notes, item.notes)
    assert.equal(vault.get(item.id).segments[0].text, 'Updated transcript')
    assert.equal(notices.length, 1)
    assert.equal(jobs.busy, false)
  },
)

test(
  'An import waiting behind a manual job can be canceled by id without canceling either the batch or the manual job',
  { timeout: 5000 },
  async (t) => {
    const { vault, jobs, add } = await fixture(t)
    const manual = add(),
      imported = add()
    const started = deferred<void>(),
      release = deferred<Response>()
    let calls = 0
    t.mock.method(globalThis, 'fetch', async () => {
      calls++
      started.resolve()
      return release.promise
    })
    const active = jobs.enqueue(manual.id)
    await started.promise
    const external = new AbortController()
    const stages: string[] = []
    const waiting = jobs.transcribeImport(imported.id, external.signal, (phase) => stages.push(phase))
    assert.equal(jobs.transcribing.has(imported.id), true)
    assert.deepEqual(stages, [])
    assert.equal(jobs.cancel(imported.id, 'transcribing'), true)
    await waiting
    assert.equal(external.signal.aborted, false)
    assert.equal(jobs.transcribing.has(manual.id), true)
    assert.equal(vault.get(imported.id).status, 'pending')
    release.resolve(Response.json({ text: 'Manual job completed' }))
    assert.equal(await active, true)
    assert.equal(calls, 1)
    assert.deepEqual(stages, [])
  },
)

test('An already aborted external signal leaves saved entries and running analysis untouched', async (t) => {
  const { vault, jobs, add } = await fixture(t)
  const item = add(true)
  const started = pendingFetch(t)
  const analysis = jobs.index(item.id)
  await started
  const external = new AbortController()
  external.abort()
  assert.equal(jobs.enqueue(item.id, undefined, undefined, external.signal), undefined)
  await jobs.index(item.id, vault.prefs, external.signal)
  assert.equal(jobs.analyzing.has(item.id), true)
  assert.equal(vault.get(item.id).updatedAt, item.updatedAt)
  jobs.cancel(item.id, 'analyzing')
  await analysis
})

test('GigaAM lookahead keeps transcription status and weights work across both channels', async (t) => {
  const { vault, audio } = await fixture(t)
  const item = vault.put({
    ...entry('meeting', 'Long synthetic meeting', ''),
    duration: 120000,
    tracks: (['mic', 'system'] as const).flatMap((channel) =>
      [0, 100000].map((start, index) => ({
        channel,
        start,
        samples: 16000,
        name: channel + '-' + String(index).padStart(6, '0') + '.flac',
      })),
    ),
  })
  for (const track of item.tracks) vault.audio(item.id, track.name, audio)
  const progress: number[] = []
  const devices: SpeechDevice[] = []
  let decodes = 0
  t.mock.method(SpeechActivity.prototype, 'open', async () => {})
  t.mock.method(SpeechActivity.prototype, 'detect', async (_samples: Float32Array, offset: number) => {
    const first = offset === 0 ? 0 : 16000 * 100
    return [{ first, end: first + 16000 }]
  })
  t.mock.method(
    Recognizer.prototype,
    'run',
    async (
      _request: Parameters<Recognizer['run']>[0],
      _signal?: AbortSignal,
      onDevice?: (device: SpeechDevice) => void,
    ) => {
      onDevice?.({ backend: 'cpu', device: 'fixture', gpu: false })
      return [{ start: 100, end: 900, text: String(++decodes) }]
    },
  )
  const segments = await recognize(
    vault,
    item,
    { ...vault.prefs, meeting: 'gigaam4', silence: true, separate: false },
    vault.root,
    (value) => progress.push(value),
    undefined,
    new AbortController().signal,
    { localPath: 'fixture', onDevice: (device) => devices.push(device) },
  )
  assert.deepEqual(
    devices.flatMap(({ stage }) => stage ?? []),
    ['preparing'],
  )
  assert.deepEqual(
    segments.map(({ channel, text }) => [channel, text]),
    [
      ['mic', '1'],
      ['system', '2'],
      ['mic', '3'],
      ['system', '4'],
    ],
  )
  assert.equal(progress[0], 0)
  assert.equal(progress.at(-1), 1)
  assert(progress.every((value, i) => !i || value >= progress[i - 1]))
  assert(progress[1] > 0 && progress[1] < 0.1, 'Preparation advances only its share of a window')
})
