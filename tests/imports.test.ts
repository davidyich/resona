import { execFileSync } from 'node:child_process'
import { test, type TestContext } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { tmpdir } from 'node:os'
import { setTimeout as delay } from 'node:timers/promises'
import { Vault } from '../desktop/vault'
import { ImportQueue } from '../desktop/imports'
import { Jobs } from '../desktop/processing'

async function fixture(t: TestContext) {
  const root = mkdtempSync(join(tmpdir(), 'resona-imports-'))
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
    meeting: 'openai',
    keys: { ...vault.prefs.keys, openai: 'test' },
  })
  const audio = Buffer.alloc(64044)
  audio.write('RIFF')
  audio.writeUInt32LE(audio.length - 8, 4)
  audio.write('WAVEfmt ', 8)
  audio.writeUInt32LE(16, 16)
  audio.writeUInt16LE(1, 20)
  audio.writeUInt16LE(1, 22)
  audio.writeUInt32LE(16000, 24)
  audio.writeUInt32LE(32000, 28)
  audio.writeUInt16LE(2, 32)
  audio.writeUInt16LE(16, 34)
  audio.write('data', 36)
  audio.writeUInt32LE(audio.length - 44, 40)
  for (let i = 44; i < audio.length; i += 2) audio.writeInt16LE(10000 * Math.sin(i / 30), i)
  const files = ['first.wav', 'second.WAV', 'third.wav', 'broken.mp3'].map((name) => join(root, name))
  for (const file of files) writeFileSync(file, file.endsWith('.mp3') ? 'bad' : audio)
  const noop = () => {}
  const jobs = new Jobs(vault, root, noop, noop, noop)
  const queue = new ImportQueue(vault, jobs, noop, noop)
  return { vault, jobs, files, queue }
}

test('A mixed selection and a second drop wait for each transcription before decoding more audio', async (t) => {
  const { vault, files, queue } = await fixture(t)
  const sizes: number[] = []
  t.mock.method(globalThis, 'fetch', async () => {
    sizes.push(vault.all().length)
    await delay(8)
    return Response.json({ text: 'Example.' })
  })
  const batch = queue.add([files[0], files[3], files[0] + '.txt', files[1]], 'meeting')
  const appended = queue.add([files[2]], 'note')
  await Promise.all([batch, appended])
  assert.deepEqual(sizes, [1, 2, 3])
  assert.equal(queue.status?.completed, 5)
  assert.equal(queue.status?.failed, 2)
  assert.equal(queue.status?.ready, 3)
  assert.equal(vault.all().filter((e) => e.kind === 'note').length, 1)
  assert.ok(vault.all().every((e) => e.status === 'ready' && e.segments.length))
})

test(
  'Stopping during transcription keeps completed work and audio, aborts the request and skips the tail',
  { timeout: 15000 },
  async (t) => {
    const { vault, files, queue, jobs } = await fixture(t)
    let calls = 0
    let aborted = false
    t.mock.method(globalThis, 'fetch', async (_url: string, options: RequestInit) => {
      if (++calls === 2) {
        const signal = options.signal!
        setImmediate(() => void queue.stop())
        await delay(10000, undefined, { signal }).catch(() => {
          aborted = signal.aborted
          throw signal.reason
        })
      }
      return Response.json({ text: 'Done.' })
    })
    await queue.add(files.slice(0, 3), 'note')
    assert.equal(aborted, true)
    assert.equal(queue.status?.phase, 'stopped')
    assert.equal(queue.status?.ready, 1)
    assert.equal(queue.status?.pending, 1)
    assert.equal(calls, 2)
    assert.equal(jobs.busy, false)
    assert.equal(vault.all().length, 2)
    assert.ok(vault.all().every((e) => vault.available(e.id)))
    await queue.transcribePending()
    assert.equal(calls, 3)
    assert.ok(vault.all().every((e) => e.status === 'ready'))
  },
)

test('With automatic transcription off the whole batch can be started manually', async (t) => {
  const { vault, files, queue } = await fixture(t)
  vault.settings({ ...vault.prefs, autoTranscribe: false })
  const request = t.mock.method(globalThis, 'fetch', async () => Response.json({ text: 'Manual.' }))
  await queue.add(files.slice(0, 2), 'meeting')
  assert.equal(request.mock.callCount(), 0)
  assert.equal(queue.status?.pending, 2)
  await queue.transcribePending()
  assert.equal(request.mock.callCount(), 2)
  assert.equal(queue.status?.ready, 2)
})

test('Stopping an import removes its incomplete vault entry, without a sync deletion', async (t) => {
  const { vault, jobs, files } = await fixture(t)
  const queue = new ImportQueue(
    vault,
    jobs,
    () => {},
    () => {},
    async (store, id, _path, signal) => {
      store.audio(id, 'system-000000.flac', Buffer.alloc(10))
      setImmediate(() => void queue.stop())
      await delay(5000, undefined, { signal })
    },
  )
  await queue.add(files, 'meeting')
  assert.equal(queue.status?.phase, 'stopped')
  assert.deepEqual(await vault.store().list(), [])
  assert.equal(queue.busy, false)
})

test('Unindexed Opus WebM, a damaged tail and a later WebA survive separate drops and a failed file', async (t) => {
  const { vault, queue, files } = await fixture(t)
  vault.settings({ ...vault.prefs, autoTranscribe: false })
  const ffmpeg = resolve('native', 'bin', process.platform === 'win32' ? 'ffmpeg.exe' : 'ffmpeg')
  const live = execFileSync(ffmpeg, [
    '-v',
    'error',
    '-f',
    'lavfi',
    '-i',
    'sine=frequency=527:duration=7',
    '-ar',
    '48000',
    '-ac',
    '2',
    '-c:a',
    'opus',
    '-strict',
    '-2',
    '-b:a',
    '64k',
    '-live',
    '1',
    '-f',
    'webm',
    'pipe:1',
  ])
  const full = join(dirname(files[0]), 'Пример встречи.WEBM')
  const partial = join(dirname(files[0]), 'partial.webm')
  const next = join(dirname(files[0]), 'next.weba')
  writeFileSync(full, live)
  writeFileSync(partial, live.subarray(0, Math.floor(live.length * 0.8)))
  writeFileSync(next, live)
  await queue.add([full], 'meeting')
  assert.equal(queue.status?.pending, 1)
  await queue.add([partial, files[3], next], 'meeting')
  assert.equal(queue.status?.pending, 3)
  assert.equal(queue.status?.failed, 1)
  assert.equal(queue.status?.issues[0].file, 'broken.mp3')
  const recordings = vault.all()
  assert.equal(recordings.length, 3)
  for (const entry of recordings) {
    assert.equal(entry.source, 'Импорт')
    assert(vault.available(entry.id))
    if (entry.title === 'partial') {
      assert(entry.duration > 0 && entry.duration < 6900)
      assert(entry.incompleteAudio)
    } else assert(Math.abs(entry.duration - 7000) < 100)
  }
})

test('A batch pins its model and a manual retry only reuses the saved audio of failed jobs', async (t) => {
  const { vault, jobs, files, queue } = await fixture(t)
  vault.settings({ ...vault.prefs, meeting: 'gigaam4' })
  const calls: string[] = []
  t.mock.method(
    jobs,
    'transcribeImport',
    async (id: string, _signal: AbortSignal, _stage: unknown, model: string) => {
      const entry = vault.get(id)
      assert(vault.available(id))
      calls.push(entry.title + ' ' + model)
      if (calls.length === 1) {
        vault.settings({ ...vault.prefs, meeting: 'openai' })
        vault.update(id, { status: 'failed', message: 'failed first pass' })
      } else vault.update(id, { status: 'ready' })
    },
  )
  await queue.add(files.slice(0, 2), 'meeting')
  assert.equal(queue.status?.retryable, 1)
  assert.equal(queue.status?.ready, 1)
  const ids = vault
    .all()
    .map((e) => e.id)
    .sort()
  await queue.transcribePending('whisperTurbo')
  assert.deepEqual(calls, ['first gigaam4', 'second gigaam4', 'first whisperTurbo'])
  assert.deepEqual(
    vault
      .all()
      .map((e) => e.id)
      .sort(),
    ids,
  )
  assert(vault.all().every((e) => e.status === 'ready'))
})
