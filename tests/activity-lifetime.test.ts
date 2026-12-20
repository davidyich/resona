import { test } from 'node:test'
import { strict as assert } from 'node:assert'
import { Activity } from '../speech/activity'

test('Activity can close repeatedly and reopen with both detectors disabled', async () => {
  const activity = new Activity()
  await activity.open('/missing-model-directory', false, false)
  const samples = new Float32Array(160)
  assert.deepEqual(await activity.detect(samples, 320), [{ first: 320, end: 480 }])
  const voice = [{ first: 320, end: 480 }]
  assert.equal(await activity.separate(samples, 320, voice, 480), voice)
  activity.close()
  activity.close()
  await activity.open('/missing-model-directory', false, false)
  assert.deepEqual(await activity.detect(samples, 0), [{ first: 0, end: 160 }])
  activity.close()
})
