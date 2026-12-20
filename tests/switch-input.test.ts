import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import childProcess from 'node:child_process'
import { syncBuiltinESMExports } from 'node:module'
import { EventEmitter } from 'node:events'
import { PassThrough } from 'node:stream'
import { entry, type Channel } from '../desktop/domain'
import { Recorder, renderAudio } from '../desktop/media'
import { Vault } from '../desktop/vault'

function device() {
  const stdout = new PassThrough()
  function send(event: unknown) {
    stdout.write(JSON.stringify(event) + '\n')
  }
  return Object.assign(new EventEmitter(), {
    stdin: new PassThrough(),
    stdout,
    stderr: new PassThrough(),
    exitCode: null,
    signalCode: null,
    ready: () => send({ type: 'ready' }),
    fail: () => send({ type: 'error', message: 'Device unavailable' }),
    audio(channel: Channel, at: number, value: number) {
      const samples = Buffer.alloc(640, value)
      send({ type: 'audio', channel, at, data: samples.toString('base64') })
      return samples
    },
  })
}
test('An active meeting keeps its timeline, device failures, late audio, pauses and independent dictation across switches', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'resona-handover-'))
  const sources: ReturnType<typeof device>[] = []
  const launch = t.mock.method(childProcess, 'spawn', () => {
    const child = device()
    sources.push(child)
    return child
  })
  syncBuiltinESMExports()
  t.after(() => {
    launch.mock.restore()
    syncBuiltinESMExports()
    rmSync(dir, { recursive: true, force: true })
  })
  let now = 1000
  t.mock.method(performance, 'now', () => now)
  const vault = await Vault.open(dir, {
    isAsyncEncryptionAvailable: async () => false,
    encryptStringAsync: async () => Buffer.alloc(0),
    decryptStringAsync: async () => ({ result: '', shouldReEncrypt: false }),
  })
  function start(kind: 'meeting' | 'dictation', source: string | Recorder) {
    return new Recorder(
      source,
      vault,
      vault.put(entry(kind, kind, 'test')),
      0,
      true,
      () => {},
      () => {},
    )
  }
  const main = start('meeting', 'test')
  const id = main.state.entryId!
  const original = sources[0]
  original.ready()
  const first = original.audio('system', 0, 1)
  original.audio('mic', 0, 5)
  now += 20
  const filter = { pid: [10, 20], mic: true, micId: 'External' }
  const rejected = main.switchInput(filter)
  sources[1].fail()
  sources[1].emit('close')
  await assert.rejects(rejected, /unavailable/)
  assert.equal(original.stdin.writableEnded, false)
  const phrase = start('dictation', main)
  const applying = main.switchInput(filter)
  const selected = sources[2]
  assert.deepEqual(launch.mock.calls[2].arguments[1], ['record', 'both', '10,20', 'External'])
  assert.equal(original.stdin.writableEnded, false)
  const second = original.audio('mic', 20, 6)
  now += 20
  selected.ready()
  await applying
  assert.ok(original.stdin.writableEnded)
  const third = selected.audio('system', 0, 3)
  const speech = selected.audio('mic', 0, 7)
  const late = original.audio('system', 20, 2)
  original.audio('system', 40, 8)
  original.emit('close')
  now += 20
  phrase.stop()
  await phrase.done
  const dictation = vault.get(phrase.state.entryId!)
  assert.deepEqual(await renderAudio(vault, dictation, 0, 640, 'mic'), Buffer.concat([second, speech]))
  main.pause()
  now += 100
  const everyone = main.switchInput({ pid: 0, mic: false, micId: 'External' })
  const whole = sources[3]
  whole.ready()
  selected.emit('close')
  await everyone
  assert.ok(main.state.paused)
  assert.equal(main.state.hasMic, false)
  assert.deepEqual(launch.mock.calls[3].arguments[1], ['record', 'system', '0'])
  whole.audio('system', 0, 9)
  now += 20
  main.pause()
  const last = whole.audio('system', 20, 4)
  const closing = main.switchInput(filter)
  main.stop()
  await assert.rejects(closing)
  sources[4].ready()
  assert.ok(sources[4].stdin.writableEnded)
  sources[4].emit('close')
  whole.emit('close')
  await main.done
  const saved = vault.get(id)
  assert.equal(saved.duration, 80)
  assert.deepEqual(
    await renderAudio(vault, saved, 0, 1280, 'system'),
    Buffer.concat([first, late, third, last]),
  )
  assert.equal(vault.all().filter((e) => e.kind === 'meeting').length, 1)
})
