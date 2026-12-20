import { test } from 'node:test'
import { strict as assert } from 'node:assert'
import { fork } from 'node:child_process'
import { getEventListeners } from 'node:events'
import { ProcessLost, shutdown, SpeechProcess, SpeechActivity, type Request } from '../speech/runtime'

test('A lost CUDA speaker worker replays its window once and keeps the bundled provider', async () => {
  const calls: Request[][] = []
  const closed: boolean[] = []
  const activity = new SpeechActivity(() => {
    const index = calls.push([]) - 1
    return {
      async run<T>(request: Request) {
        calls[index].push(request)
        if (request.op !== 'separate') return undefined as T
        if (!index) throw new ProcessLost()
        return { regions: request.voice, backend: 'Vulkan' } as T
      },
      async close() {
        closed[index] = true
      },
    }
  })
  const samples = new Float32Array(400)
  const voice = [{ first: 100, end: 200 }]
  await activity.open('models', true, true, undefined, true)
  assert.deepEqual(await activity.separate(samples, 0, voice, 400), voice)
  assert.deepEqual(calls[0][1], calls[1][2])
  assert.equal(closed[0], true)
  assert.equal(activity.separationBackend, 'Vulkan')
  await activity.separate(samples, 400, [{ first: 500, end: 600 }], 800)
  activity.close()
  assert.deepEqual(
    calls.map((worker) => worker.map((r) => r.op)),
    [
      ['open', 'separate'],
      ['open', 'open', 'separate', 'separate'],
    ],
  )
  assert.deepEqual(closed, [true, true])
})

test(
  'A disconnected speech worker releases its request, cancellation handler and shutdown barrier',
  { timeout: 8000 },
  async (t) => {
    const child = fork('speech-fixture', [], {
      execArgv: [
        '-e',
        'process.on("message", () => {}); process.on("disconnect", () => process.exit(0))',
      ],
      stdio: ['ignore', 'ignore', 'ignore', 'ipc'],
    })
    t.after(() => {
      if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL')
    })
    const worker = new SpeechProcess(child)
    const controller = new AbortController()
    const pending = worker.run(
      { op: 'open', dir: '', silence: false, separate: false },
      controller.signal,
    )
    child.disconnect()
    await assert.rejects(pending, ProcessLost)
    await Promise.all([worker.close(), shutdown()])
    assert.equal(getEventListeners(controller.signal, 'abort').length, 0)
    assert.equal(worker.alive, false)
    assert.ok(child.exitCode !== null || child.signalCode !== null)
  },
)
