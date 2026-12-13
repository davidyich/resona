import assert from 'node:assert/strict'
import { mkdtemp, readdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { installModel } from '../speech/models'

test('model downloads publish measured byte rates and remove partial files after cancellation', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'resona-model-progress-'))
  t.after(() => rm(dir, { recursive: true, force: true }))
  let now = 0
  t.mock.method(performance, 'now', () => (now += 400))
  t.mock.method(globalThis, 'fetch', async () => {
    let sent = 0
    return new Response(
      new ReadableStream({
        pull(controller) {
          if (++sent > 4) controller.close()
          else controller.enqueue(new Uint8Array(64 * 1024))
        },
      }),
    )
  })
  const controller = new AbortController()
  const samples: { fraction: number; speed: number }[] = []
  await assert.rejects(
    installModel(
      dir,
      'silero',
      (fraction, speed = 0) => {
        samples.push({ fraction, speed })
        if (speed > 0) controller.abort()
      },
      controller.signal,
    ),
    { name: 'AbortError' },
  )
  assert.equal(samples[0].fraction, 0)
  const measured = samples.find((sample) => sample.speed > 0)!
  assert.ok(measured)
  assert.ok(measured.fraction > 0 && measured.fraction < 1)
  assert.equal(measured.speed, (64 * 1024) / 0.4)
  assert.deepEqual(await readdir(dir), [])
})

test('fraction-only progress callbacks still receive download updates without consuming speed', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'resona-model-legacy-progress-'))
  t.after(() => rm(dir, { recursive: true, force: true }))
  let now = 0
  t.mock.method(performance, 'now', () => (now += 400))
  t.mock.method(
    globalThis,
    'fetch',
    async () =>
      new Response(
        new ReadableStream({
          start(stream) {
            stream.enqueue(new Uint8Array(64 * 1024))
            stream.close()
          },
        }),
      ),
  )
  const controller = new AbortController()
  const fractions: number[] = []
  const legacyCallback = (fraction: number) => {
    fractions.push(fraction)
    if (fraction > 0) controller.abort()
  }
  await assert.rejects(installModel(dir, 'silero', legacyCallback, controller.signal), {
    name: 'AbortError',
  })
  assert.equal(fractions[0], 0)
  assert.ok(fractions.some((fraction) => fraction > 0 && fraction < 1))
  assert.deepEqual(await readdir(dir), [])
  const complete: number[] = []
  await installModel(dir, 'openai', (fraction) => {
    complete.push(fraction)
  })
  assert.deepEqual(complete, [1])
})
