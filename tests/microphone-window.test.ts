import { test } from 'node:test'
import assert from 'node:assert/strict'
import { MicrophoneWindow } from '../desktop/microphone-window'
import { Timeline } from '../desktop/media'

function samples(count: number, start = 0) {
  const pcm = Buffer.alloc(count * 2)
  for (let i = 0; i < count; i++) pcm.writeInt16LE((start + i) % 30000, i * 2)
  return pcm
}

test('dictation slices only its own interval, including delayed mic packets, without changing the source', async () => {
  const all = samples(1600)
  const before = Buffer.from(all)
  const received: Buffer[] = []
  const offsets: number[] = []
  const clip = new MicrophoneWindow(1025, (at, bytes) => {
    offsets.push(at)
    received.push(bytes)
  })
  const send = (ms: number) => clip.push(1000 + ms, all.subarray(ms * 32, (ms + 20) * 32))
  send(0)
  send(20)
  clip.stop(42.5)
  send(40)
  send(60)
  await clip.done
  send(80)
  assert.deepEqual(offsets, [0, 15, 35])
  assert.deepEqual(Buffer.concat(received), before.subarray(25 * 32, 67.5 * 32))
  assert.deepEqual(all, before)
})

test('resuming excludes packets captured while dictation was paused', async () => {
  const chunks: Buffer[] = []
  const clip = new MicrophoneWindow(800, (_, bytes) => chunks.push(bytes))
  clip.resume(150)
  clip.push(900, samples(400))
  clip.push(940, samples(320))
  clip.close()
  await clip.done
  assert.deepEqual(chunks, [samples(160, 160)])
})

test('a microphone tap preserves gaps and long phrases across independent FLAC chunk boundaries', async () => {
  const tracks: { start: number; samples: number }[] = []
  const output = new Timeline((track) => tracks.push(track))
  const clip = new MicrophoneWindow(59000, (at, bytes) => output.add('mic', at, bytes))
  clip.push(59000, samples(31 * 16000))
  clip.push(90300, samples(16000))
  clip.close()
  clip.stop(33000)
  await clip.done
  output.finish()
  assert.deepEqual(
    tracks.map(({ start, samples }) => [start, samples]),
    [
      [0, 480000],
      [30000, 16000],
      [31300, 16000],
    ],
  )
})

test('loss of the source cannot hold a stopped dictation open or feed it later speech', async () => {
  const chunks: Buffer[] = []
  const clip = new MicrophoneWindow(0, (_, bytes) => chunks.push(bytes))
  clip.stop(100)
  clip.stop(1000)
  await clip.done
  clip.push(1, samples(40))
  assert.equal(chunks.length, 0)
})
