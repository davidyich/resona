import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { setTimeout as delay } from 'node:timers/promises'
import { claimOriginal, waitForOriginal } from '../desktop/library-ownership'

test('A regular instance wins both launch orders and waits for active Test writes', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'resona-owner-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  assert.equal(
    claimOriginal(dir, () => true),
    undefined,
  )
  let probes = 0
  assert.equal(
    claimOriginal(dir, () => ++probes === 2),
    undefined,
  )
  assert.deepEqual(readdirSync(dir), [])
  const release = claimOriginal(dir, () => false)
  assert.ok(release)
  assert.equal(
    claimOriginal(dir, () => false),
    undefined,
  )
  let opened = false
  const ready = waitForOriginal(dir).then(() => (opened = true))
  await delay(110)
  assert.equal(opened, false)
  release()
  await ready
  assert.equal(opened, true)
  assert.deepEqual(readdirSync(dir), [])
})
