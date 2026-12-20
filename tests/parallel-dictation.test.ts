import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import childProcess from 'node:child_process'
import { syncBuiltinESMExports } from 'node:module'
import { EventEmitter } from 'node:events'
import { PassThrough } from 'node:stream'
import { entry } from '../desktop/domain'
import { Recorder, renderAudio } from '../desktop/media'
import { Vault } from '../desktop/vault'

for (const kind of ['meeting', 'note'] as const)
  test(kind + ' shares microphone audio with dictation and keeps independent controls', async (t) => {
    const dir = mkdtempSync(join(tmpdir(), 'resona-parallel-'))
    const child = Object.assign(new EventEmitter(), {
      stdin: new PassThrough(),
      stdout: new PassThrough(),
      stderr: new PassThrough(),
      exitCode: null,
      signalCode: null,
    })
    const launch = t.mock.method(childProcess, 'spawn', () => child)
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
    const start = (kind: 'dictation' | 'meeting' | 'note', source: string | Recorder, mic = true) => {
      const item = vault.put(entry(kind, kind, 'test'))
      return new Recorder(
        source,
        vault,
        item,
        0,
        mic,
        () => {},
        () => {},
      )
    }
    const send = (event: unknown) => child.stdout.write(JSON.stringify(event) + '\n')
    const packet = (channel: 'mic' | 'system', at: number, value: number) => {
      const pcm = Buffer.alloc(640, value)
      send({ type: 'audio', channel, at, data: pcm.toString('base64') })
      return pcm
    }
    const read = (recorder: Recorder, channel: 'mic' | 'system') => {
      const item = vault.get(recorder.state.entryId!)
      return renderAudio(vault, item, 0, Math.round(item.duration * 16), channel)
    }
    const main = start(kind, 'test')
    t.after(() => {
      child.emit('close')
      void main.done.catch(() => {})
    })
    assert(!main.canDictate)
    send({ type: 'ready' })
    const before = packet('mic', 0, 1)
    const system = kind === 'meeting' ? packet('system', 0, 9) : undefined
    now += 20
    const phrase = start('dictation', main)
    assert(!main.canDictate)
    now += 20
    phrase.stop()
    // The final packet arrives after key-up, as on delayed loopback capture.
    const during = packet('mic', 20, 2)
    if (system) packet('system', 20, 8)
    await phrase.done
    assert(!child.stdin.writableEnded)
    assert(main.canDictate)
    assert.deepEqual(await read(phrase, 'mic'), during)
    assert(vault.get(phrase.state.entryId!).tracks.every((track) => track.channel === 'mic'))
    const second = start('dictation', main)
    const after = packet('mic', 40, 3)
    now += 20
    main.pause()
    await second.done
    assert(main.state.paused && !main.canDictate)
    assert.deepEqual(await read(second, 'mic'), after)
    now += 250
    main.pause()
    assert(main.canDictate)
    const last = start('dictation', main)
    const tail = packet('mic', 310, 4)
    now += 20
    main.stop()
    child.emit('close')
    await Promise.all([main.done, last.done])
    assert.deepEqual(await read(last, 'mic'), tail)
    assert.deepEqual(await read(main, 'mic'), Buffer.concat([before, during, after, tail]))
    if (system) assert.deepEqual((await read(main, 'system')).subarray(0, system.length), system)
    assert.equal(launch.mock.callCount(), 1)
  })
