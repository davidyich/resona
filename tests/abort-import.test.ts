import assert from 'node:assert/strict'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { setTimeout as delay } from 'node:timers/promises'
import type { Vault } from '../desktop/vault'

test(
  'Audio import cancels while ffmpeg is waiting without emitting PCM',
  {
    skip: process.platform === 'win32' && 'The ffmpeg fixture uses a POSIX shell',
    timeout: 5000,
  },
  async (t) => {
    const root = mkdtempSync(join(tmpdir(), 'resona-import-'))
    const controller = new AbortController()
    t.after(() => rmSync(root, { recursive: true, force: true }))
    const bin = join(root, 'native', 'bin')
    mkdirSync(bin, { recursive: true })
    writeFileSync(
      join(bin, 'ffmpeg'),
      [
        '#!/bin/sh',
        "trap '' TERM",
        'while [ "$#" -gt 1 ] && [ "$1" != "-i" ]; do shift; done',
        '[ "$1" = "-i" ] || exit 1',
        'echo "$$" > "$2"',
        'exec /bin/sleep 30',
      ].join('\n'),
      { mode: 0o700 },
    )
    const cwd = process.cwd()
    const { ingest, importAudio } = await (async () => {
      process.chdir(root)
      try {
        return await import('../desktop/media')
      } finally {
        process.chdir(cwd)
      }
    })()
    const reason = new Error('Import canceled')
    const ready = join(root, 'pid')
    await assert.rejects(importAudio(ready, AbortSignal.abort(reason)).next(), (err) => err === reason)
    assert.equal(existsSync(ready), false)

    const vault = new Proxy(
      {},
      {
        get() {
          assert.fail('A canceled import must not access the vault')
        },
      },
    ) as Vault
    const result = ingest(vault, 'entry', ready, controller.signal)
    const rejection = assert.rejects(result, (err) => err === reason)
    try {
      let pid = 0
      for (let attempt = 0; attempt < 100 && !pid; attempt++) {
        if (existsSync(ready)) pid = Number(readFileSync(ready, 'utf8'))
        if (!pid) await delay(10)
      }
      assert.ok(pid > 0, 'ffmpeg started before cancellation')
      controller.abort(reason)
      await rejection
      assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' })
    } finally {
      controller.abort(reason)
      await result.catch(() => {})
    }
  },
)
