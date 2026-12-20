import { test } from 'node:test'
import assert from 'node:assert/strict'
import { dictationRegions } from '../speech/dictation-regions'
import { SAMPLE_RATE as rate } from '../speech/types'

test('Parakeet retains short pauses in one audio context without mutating VAD regions', () => {
  const regions = [
    { first: 0, end: 17152 },
    { first: 22272, end: 63286 },
  ]
  assert.deepEqual(dictationRegions(regions, 'parakeet'), [{ first: 0, end: 63286 }])
  assert.equal(regions[0].end, 17152)
  for (const model of ['gigaam', 'gigaam4', 'openai'])
    assert.equal(dictationRegions(regions, model), regions)
})
test('long pauses and caller window boundaries remain separate', () => {
  const first = [
    { first: 0, end: rate },
    { first: 3 * rate, end: 4 * rate },
  ]
  assert.deepEqual(dictationRegions(first, 'parakeet'), first)
  assert.deepEqual(dictationRegions([{ first: 21 * rate, end: 22 * rate }], 'parakeet'), [
    { first: 21 * rate, end: 22 * rate },
  ])
})
