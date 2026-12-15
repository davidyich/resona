import { test } from 'node:test'
import assert from 'node:assert/strict'
import { editParagraph, transcriptGroups } from '../ui/transcript'
import type { Segment } from '../desktop/domain'

const turn = (start: number, text: string, patch: Partial<Segment> = {}): Segment => ({
  start,
  end: start + 1000,
  channel: 'system',
  text,
  ...patch,
})

test('short adjacent source segments group without changing stored text or timestamps', () => {
  const segments = [turn(0, 'First'), turn(1500, 'second'), turn(3000, 'third')]
  const before = structuredClone(segments)
  const groups = transcriptGroups(segments)
  assert.equal(groups.length, 1)
  assert.deepEqual(groups[0], {
    first: 0,
    last: 2,
    segment: { ...segments[0], end: 4000, text: 'First second third' },
  })
  assert.deepEqual(segments, before)
})

test('source changes, overlap, silence and diarized turn boundaries stay separate', () => {
  for (const patch of [
    { channel: 'mic' as const },
    { start: 500 },
    { start: 5000 },
    { turnStart: true },
    { speaker: 2 },
  ]) {
    assert.equal(transcriptGroups([turn(0, 'One'), turn(1500, 'Two', patch)]).length, 2)
  }
  assert.equal(
    transcriptGroups([turn(0, 'One', { speaker: 52 }), turn(1500, 'Two', { speaker: 52 })]).length,
    1,
  )
})

test('groups stay bounded on a long meeting and retain every source index', () => {
  const segments = Array.from({ length: 3600 }, (_, index) => turn(index * 1500, `Text ${index}.`))
  const groups = transcriptGroups(segments)
  assert.ok(groups.length < segments.length / 10)
  assert.equal(groups[0].first, 0)
  assert.equal(groups.at(-1)?.last, segments.length - 1)
  for (let index = 0; index < groups.length; index++) {
    const group = groups[index]
    assert.ok(group.segment.end - group.segment.start <= 45_000)
    assert.ok(group.segment.text.length <= 640)
    if (index) assert.equal(group.first, groups[index - 1].last + 1)
  }
})

test('diarization keeps turn boundaries local without allocating meeting-wide identities', async () => {
  const { Activity } = await import('../speech/activity')
  const activity = new Activity()
  // Exercise the real partitioning path with deterministic native turn results;
  // no model, microphone, profile or audio recording is opened.
  Object.assign(activity, {
    diar: {
      run: async () => [
        { t0Ms: 0, t1Ms: 500, speakerId: 0 },
        { t0Ms: 500, t1Ms: 1000, speakerId: 1 },
      ],
    },
  })
  const samples = new Float32Array(16_000)
  const first = await activity.separate(samples, 0, [{ first: 0, end: 16_000 }], 0)
  const second = await activity.separate(samples, 160_000, [{ first: 160_000, end: 176_000 }], 160_000)
  assert.deepEqual(
    first.map((turn) => turn.speaker),
    [0, 1],
  )
  assert.deepEqual(
    second.map((turn) => turn.speaker),
    [0, 1],
  )
  assert.equal(first[0].end, first[1].first)
  assert.equal(second[0].end, second[1].first)
})

test('Inline paragraph edits keep phrase times and the words outside the edited span', () => {
  const source = [turn(0, 'Мы решили'), turn(1500, 'исправить это'), turn(3000, 'в пятницу.')]
  const changed = editParagraph(source, 'Мы решили сделать всё в пятницу.')
  assert.equal(changed[0], source[0])
  assert.equal(changed[2], source[2])
  assert.equal(changed[1].text, 'сделать всё')
  for (const text of [
    'Мы отложили до пятницы.',
    'Мы решили в пятницу.',
    'Сначала мы решили исправить это в пятницу. Потом передумали.',
  ]) {
    const result = editParagraph(source, text)
    assert.deepEqual(
      result.map(({ text, ...timing }) => timing),
      source.map(({ text, ...timing }) => timing),
    )
    assert.equal(
      result
        .map((e) => e.text)
        .filter(Boolean)
        .join(' '),
      text,
    )
  }
  assert.equal(source[1].text, 'исправить это')
})

test('overlapping windows continue a voice despite native slot renumbering', async () => {
  const { Activity } = await import('../speech/activity')
  const activity = new Activity()
  let slot = 0
  Object.assign(activity, {
    diar: {
      run: async (samples: Float32Array) => [{ t0Ms: 0, t1Ms: samples.length / 16, speakerId: slot++ }],
    },
  })
  const samples = new Float32Array(160_000)
  const first = await activity.separate(samples, 0, [{ first: 0, end: 160_000 }], 128_000)
  const second = await activity.separate(samples, 96_000, [{ first: 96_000, end: 256_000 }], 224_000)
  assert.equal(first[0].continuesPrevious, undefined)
  assert.equal(second[0].continuesPrevious, true)
  assert.equal(second[0].speaker, 1)
  const disconnected = await activity.separate(
    samples,
    400_000,
    [{ first: 400_000, end: 560_000 }],
    528_000,
  )
  assert.equal(disconnected[0].continuesPrevious, undefined)
})

test('a real boundary change and empty results do not carry a voice forward', async () => {
  const { Activity } = await import('../speech/activity')
  const activity = new Activity()
  let run = 0
  Object.assign(activity, {
    diar: {
      run: async () => {
        run++
        if (run === 1) return [{ t0Ms: 0, t1Ms: 10_000, speakerId: 0 }]
        if (run === 2)
          return [
            { t0Ms: 0, t1Ms: 2000, speakerId: 1 },
            { t0Ms: 2000, t1Ms: 10_000, speakerId: 0 },
          ]
        return []
      },
    },
  })
  const samples = new Float32Array(160_000)
  await activity.separate(samples, 0, [{ first: 0, end: 160_000 }], 128_000)
  const changed = await activity.separate(samples, 96_000, [{ first: 96_000, end: 256_000 }], 224_000)
  assert.equal(changed.find((region) => region.end > 128_000)?.continuesPrevious, undefined)
  const empty = await activity.separate(samples, 192_000, [{ first: 192_000, end: 352_000 }], 320_000)
  assert.deepEqual(empty, [{ first: 192_000, end: 352_000 }])
})
