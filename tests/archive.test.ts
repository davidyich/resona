import { randomBytes } from 'node:crypto'
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { Vault, KeyStoreUnavailable } from '../desktop/vault'
import { entry } from '../desktop/domain'
import { daySummary } from '../desktop/analysis'
import { Timeline, encode, renderAudio, audioResponse } from '../desktop/media'

const keychain = {
  isAsyncEncryptionAvailable: async () => true,
  encryptStringAsync: async (s: string) => Buffer.from(s),
  decryptStringAsync: async (b: Buffer) => ({ result: b.toString(), shouldReEncrypt: false }),
}
test('A denied key store request leaves the original vault intact for a retry', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'resona-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const deny = async (): Promise<never> => {
    throw Error('Access denied')
  }
  writeFileSync(
    join(dir, 'master.key'),
    await keychain.encryptStringAsync(randomBytes(32).toString('base64')),
  )
  const original = await Vault.open(dir, keychain)
  assert.equal(original.libraryProtection, 'system')
  original.settings({ ...original.prefs, repo: 'sample/library' })
  const saved = readFileSync(join(dir, 'master.key'))
  await assert.rejects(Vault.open(dir, { ...keychain, decryptStringAsync: deny }), KeyStoreUnavailable)
  assert.deepEqual(readFileSync(join(dir, 'master.key')), saved)
  const reopened = await Vault.open(dir, keychain)
  assert.equal(reopened.prefs.repo, 'sample/library')
})
test('Two channels retain their offset after encrypted FLAC round trip and a ranged seek', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'resona-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const store = await Vault.open(dir, keychain)
  const e = entry('meeting', 'Приватная встреча', 'test')
  const jobs: Promise<unknown>[] = []
  await store.setEncryption(true)
  const timeline = new Timeline((track, pcm) => {
    e.tracks.push(track)
    jobs.push(encode(pcm).then((flac) => store.audio(e.id, track.name, flac)))
  })
  const pulse = Buffer.alloc(3200)
  pulse.writeInt16LE(10500)
  timeline.add('system', 0, pulse)
  timeline.add('mic', 55, pulse)
  timeline.add('system', 250, pulse)
  timeline.finish()
  await Promise.all(jobs)
  // The speech runtime must still be loadable after the first native codec call.
  await import('transcribe-cpp')
  store.put({ ...e, duration: timeline.duration, status: 'ready' })
  const restored = await Vault.open(dir, keychain)
  const mixed = await renderAudio(restored, restored.get(e.id), 0, 16000)
  assert.deepEqual(
    [0, 55, 100, 250].map((at) => mixed.readInt16LE(at * 32)),
    [10500, 10500, 0, 10500],
  )
  const part = audioResponse(
    restored,
    new Request('resona-audio://' + e.id + '/mic', { headers: { Range: 'bytes=1804-1811' } }),
  )
  assert.equal(part.status, 206)
  assert.equal(Buffer.from(await part.arrayBuffer()).readInt16LE(), 10500)
  const path = join(dir, e.id + '.box')
  const bytes = readFileSync(path)
  assert(!bytes.includes(e.title))
  assert(!readFileSync(join(dir, e.id, e.tracks[0].name + '.box')).includes('fLaC'))
  bytes[bytes.length - 1] ^= 1
  writeFileSync(path, bytes)
  await assert.rejects(Vault.open(dir, keychain))
})

test('Long dictation keeps every encrypted chunk after reopening and supports playback seeks', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'resona-playback-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const store = await Vault.open(dir, keychain)
  const e = entry('dictation', 'Long dictation', 'test')
  const expected = Buffer.alloc(16000 * 65 * 2)
  for (let sample = 0; sample < expected.length / 2; sample++)
    expected.writeInt16LE(Math.round(6000 * Math.sin((sample * 2 * Math.PI * 440) / 16000)), sample * 2)
  const jobs: Promise<unknown>[] = []
  await store.setEncryption(true)
  const timeline = new Timeline((track, pcm) => {
    e.tracks.push(track)
    jobs.push(encode(pcm).then((flac) => store.audio(e.id, track.name, flac)))
  })
  timeline.add('mic', 0, expected)
  timeline.finish()
  await Promise.all(jobs)
  store.put({ ...e, duration: timeline.duration, status: 'ready' })

  const restored = await Vault.open(dir, keychain)
  assert.equal(restored.available(e.id), true)
  assert.deepEqual(
    restored.get(e.id).tracks.map((track) => track.samples),
    [480000, 480000, 80000],
  )
  const url = 'resona-audio://' + e.id + '/mic'
  const full = audioResponse(restored, new Request(url))
  const wav = Buffer.from(await full.arrayBuffer())
  assert.equal(full.status, 200)
  assert.equal(wav.readUInt32LE(40), expected.length)
  assert.deepEqual(wav.subarray(44), expected)
  // Seek across both FLAC boundaries, including an odd-byte range and an open-ended tail.
  for (const [start, end] of [
    [44 + 30 * 32000 - 3, 44 + 30 * 32000 + 4],
    [44 + 60 * 32000 - 2, 44 + 60 * 32000 + 3],
    [44 + 64 * 32000, undefined],
  ] as const) {
    const response = audioResponse(
      restored,
      new Request(url, { headers: { Range: `bytes=${start}-${end ?? ''}` } }),
    )
    assert.equal(response.status, 206)
    assert.equal(
      response.headers.get('Content-Range'),
      `bytes ${start}-${end ?? wav.length - 1}/${wav.length}`,
    )
    assert.deepEqual(
      Buffer.from(await response.arrayBuffer()),
      wav.subarray(start, end === undefined ? undefined : end + 1),
    )
  }
})

test('Daily digest uses local dates, crosses midnight, excludes adjacent meetings and dictations', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'resona-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const store = await Vault.open(dir, keychain)
  const midnight = +new Date(2026, 11, 12)
  const meeting = {
    ...entry('meeting', 'Синк', ''),
    createdAt: midnight - 60000,
    endedAt: midnight + 60000,
    notes: 'Проверить сборку',
  }
  const digest = await daySummary(
    store.prefs,
    [
      meeting,
      { ...meeting, title: 'Вчера', endedAt: midnight },
      { ...meeting, title: 'Завтра', createdAt: +new Date(2026, 11, 13) },
      { ...meeting, title: 'Личное', kind: 'dictation' },
    ],
    '2026-12-12',
    false,
  )
  assert.match(digest.notes, /Синк\nПроверить сборку/)
  assert.doesNotMatch(digest.notes, /Вчера|Завтра|Личное/)
})

import { SilenceReminder } from '../desktop/silence'
test('Meeting reminders wait for sustained silence, survive missing input and rearm after confirmation', () => {
  const reminder = new SilenceReminder()
  const noise = Buffer.alloc(6400, 1)
  reminder.observe(295000, noise, 257)
  assert.equal(reminder.due(299999, 5), false)
  assert.equal(reminder.due(300000, 5), true)
  assert.equal(reminder.due(700000, 5), false)
  reminder.reset(700000)
  reminder.observe(800000, Buffer.alloc(6400, 4), 1028)
  assert.equal(reminder.due(1000001, 5), false)
  assert.equal(reminder.due(1100000, 5), true)
  assert.equal(new SilenceReminder().due(21600000, 0), false)
})
