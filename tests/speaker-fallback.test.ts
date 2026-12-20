import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Activity } from '../speech/activity'

test('GPU speaker failure replays the same window on CPU and retains that lane', async () => {
  const activity = new Activity()
  const samples = new Float32Array(16000).fill(0.1)
  const attempts: Float32Array[] = []
  let reopens = 0
  Object.assign(activity, {
    diarPath: 'fixture',
    diarGpu: true,
    diar: {
      run: async (pcm: Float32Array) => {
        attempts.push(pcm)
        throw Error('device lost')
      },
    },
    openDiarizer: async (path: string, accelerated: boolean) => {
      assert.equal(path, 'fixture')
      assert.equal(accelerated, false)
      reopens++
      Object.assign(activity, {
        diarGpu: false,
        diar: {
          run: async (pcm: Float32Array) => {
            attempts.push(pcm)
            return [{ t0Ms: 100, t1Ms: 900, speakerId: 2 }]
          },
        },
      })
    },
  })
  const voice = [{ first: 32000, end: 48000 }]
  const first = await activity.separate(samples, 32000, voice, 48000)
  assert.deepEqual(first, [{ ...voice[0], speaker: 2 }])
  assert.equal(attempts[0], attempts[1])
  assert.deepEqual([...attempts[0]], [...samples])
  assert.deepEqual(await activity.separate(samples, 32000, voice, 48000), first)
  assert.equal(reopens, 1)
  assert.equal(attempts.length, 3)
})

test('a failed CPU speaker replay is reported rather than silently dropping speaker data', async () => {
  const activity = new Activity()
  let reopens = 0
  Object.assign(activity, {
    diarPath: 'fixture',
    diarGpu: true,
    diar: {
      run: async () => {
        throw Error('gpu failed')
      },
    },
    openDiarizer: async () => {
      reopens++
      Object.assign(activity, {
        diarGpu: false,
        diar: {
          run: async () => {
            throw Error('cpu failed')
          },
        },
      })
    },
  })
  await assert.rejects(
    activity.separate(new Float32Array(16000), 0, [{ first: 0, end: 16000 }], 16000),
    /cpu failed/,
  )
  assert.equal(reopens, 1)
})
