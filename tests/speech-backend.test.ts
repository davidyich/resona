import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { BackendInfo } from 'transcribe-cpp'
import { gigaamWindow, splitSpeakerTurn } from '../speech/gigaam-window'
import { Recognizer } from '../speech'
import { ProcessLost, type LocalRequest, type Request } from '../speech/runtime'
import { vulkanDevice, type SpeechDevice } from '../speech/backend'

const adapter = (
  deviceType: BackendInfo['deviceType'],
  memoryFree = 0,
  kind = 'vulkan',
): BackendInfo => ({
  kind,
  name: kind,
  deviceType,
  description: kind,
  memoryFree,
  memoryTotal: memoryFree,
  deviceId: null,
  deviceUuid: null,
  index: null,
})
test('Vulkan selection uses the real registry object and prefers discrete video memory', () => {
  const best = adapter('gpu', 800)
  const integrated = adapter('igpu', 900)
  assert.equal(vulkanDevice([integrated, adapter('gpu', 400), best, adapter('cpu', 1500)]), best)
  assert.equal(vulkanDevice([integrated]), integrated)
  assert.equal(vulkanDevice([adapter('cpu'), adapter('gpu', 100, 'metal')]), undefined)
})

const request: LocalRequest = {
  op: 'recognize',
  model: 'gigaam4',
  path: 'fixture',
  language: 'ru',
  pcm: new Uint8Array([5, 0]),
}
const gpu = { device: 'test adapter', backend: 'vulkan', gpu: true }
const cpu = { device: 'test processor', backend: 'cpu', gpu: false }

for (const failure of [new ProcessLost(), Error('device lost')]) {
  test(
    'One CPU replay per failed fragment and no more GPU retries in the same meeting: ' +
      failure.message,
    async (t) => {
      const calls: string[] = []
      let failures = 0
      const recognizer = new Recognizer(60000, true, 'win32', () => {
        let alive = true
        return {
          get alive() {
            return alive
          },
          async close() {
            alive = false
            calls.push('closed')
          },
          async run<T>(req: Request, _signal?: AbortSignal, notify?: (info: SpeechDevice) => void) {
            if (req.op !== 'recognize') throw Error('wrong operation')
            const accelerated = req.backend === 'vulkan'
            calls.push(req.backend + ' ' + req.pcm[0])
            notify?.(accelerated ? gpu : cpu)
            if (accelerated && req.pcm[0] === 5 && !failures++) throw failure
            return [{ text: 'ok' }] as T
          },
        }
      })
      t.after(() => recognizer.clear())
      const first = new AbortController().signal
      const devices: SpeechDevice[] = []
      await recognizer.run({ ...request, pcm: new Uint8Array([3, 0]) }, first)
      await recognizer.run(request, first, (d) => devices.push(d))
      await recognizer.run({ ...request, pcm: new Uint8Array([7, 0]) }, first)
      await recognizer.run(request, new AbortController().signal)
      assert.deepEqual(calls, ['vulkan 3', 'vulkan 5', 'closed', 'cpu 5', 'cpu 7', 'vulkan 5'])
      assert.deepEqual(devices, [gpu, { ...cpu, fallback: 'vulkan' }])
    },
  )
}
test('A cancelled recognition never replays the fragment on CPU', async (t) => {
  const controller = new AbortController()
  let calls = 0
  const recognizer = new Recognizer(60000, true, 'win32', () => ({
    alive: true,
    async close() {},
    async run<T>(): Promise<T> {
      calls++
      controller.abort()
      throw new ProcessLost()
    },
  }))
  t.after(() => recognizer.clear())
  await assert.rejects(recognizer.run(request, controller.signal), { name: 'AbortError' })
  assert.equal(calls, 1)
})

test('A short speaker turn keeps complete words and punctuation across a mid-word cut', () => {
  const phrase = {
    start: 300,
    end: 3200,
    text: 'Здравствуйте! Доброе утро.',
    wordStarts: [300, 1140, 1520],
  }
  assert.deepEqual(splitSpeakerTurn(phrase, 700), [
    { start: 300, end: 700, text: 'Здравствуйте!' },
    { start: 1140, end: 3200, text: 'Доброе утро.' },
  ])
  for (const wordStarts of [undefined, [300, 1140], [300, 1520, 1140], [300, Number.NaN, 1520]]) {
    const original = { ...phrase, wordStarts }
    assert.deepEqual(splitSpeakerTurn(original, 700), [original])
  }
})

test('Meeting windows trim only digital silence and retain absolute sample offsets', () => {
  const samples = new Float32Array(32000)
  assert.equal(gigaamWindow(samples, 0, samples.length), undefined)
  samples[1440] = 1 / 32768
  samples[24000] = -1 / 32768
  assert.deepEqual(gigaamWindow(samples, 100, samples.length), { start: 1040, end: 28001 })
  assert.deepEqual(gigaamWindow(samples, 1440, 24001), { start: 1440, end: 24001 })
  assert.equal(gigaamWindow(samples, 1441, 24000), undefined)
})

test('An unavailable CUDA adapter replays the same window on Vulkan, then reuses Vulkan for the meeting', async (t) => {
  const attempts: string[] = []
  const reports: SpeechDevice[] = []
  const recognizer = new Recognizer(60000, true, 'win32', () => {
    let open = true
    return {
      get alive() {
        return open
      },
      async close() {
        open = false
      },
      async run<T>(req: Request, _signal?: AbortSignal, notify?: (info: SpeechDevice) => void) {
        if (req.op !== 'recognize') throw Error('wrong operation')
        attempts.push(req.backend + ' ' + req.pcm[0])
        if (req.backend === 'cuda') throw Error('no driver')
        notify?.(gpu)
        return [] as T
      },
    }
  })
  t.after(() => recognizer.clear())
  const signal = new AbortController().signal
  for (const sample of [5, 7]) {
    await recognizer.run(
      { ...request, pcm: new Uint8Array([sample, 0]), cudaRoot: 'fixture' },
      signal,
      (device) => reports.push(device),
    )
  }
  assert.deepEqual(attempts, ['cuda 5', 'vulkan 5', 'vulkan 7'])
  assert.deepEqual(reports, [
    { ...gpu, fallback: 'cuda' },
    { ...gpu, fallback: 'cuda' },
  ])
})

test('A meeting retains the worker during preparation and releases it after the job', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  let open = true
  const recognizer = new Recognizer(15000, true, 'win32', () => ({
    get alive() {
      return open
    },
    async close() {
      open = false
    },
    async run<T>() {
      return [] as T
    },
  }))
  const release = recognizer.retain()
  await recognizer.run(request)
  t.mock.timers.tick(16000)
  assert.equal(open, true)
  release()
  t.mock.timers.tick(16000)
  assert.equal(open, false)
})
