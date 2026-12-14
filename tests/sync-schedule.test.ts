import { test } from 'node:test'
import assert from 'node:assert/strict'
import { SyncSchedule, syncIntervals } from '../desktop/sync-schedule'

for (const minutes of syncIntervals) {
  test(`Auto-sync honors the ${minutes}-minute interval and pauses while disabled`, () => {
    const timer = new SyncSchedule()
    const prefs = { autoSync: true, syncMinutes: minutes, repo: 'sample/archive' }
    assert.equal(timer.due(prefs, 0), true)
    timer.started(0)
    assert.equal(timer.due(prefs, minutes * 60000 - 1), false)
    assert.equal(timer.due(prefs, minutes * 60000), true)
    assert.equal(timer.due({ ...prefs, autoSync: false }, minutes * 60000), false)
    assert.equal(timer.due({ ...prefs, repo: '' }, minutes * 60000), false)
    timer.started(minutes * 60000)
    assert.equal(timer.due(prefs, minutes * 60000 + 1), false)
  })
}

test('Changing the interval uses the last real attempt, and a manual sync postpones the next auto-sync', () => {
  const timer = new SyncSchedule()
  const prefs = { autoSync: true, syncMinutes: 2, repo: 'sample/archive' }
  timer.started(1000)
  assert.equal(timer.due({ ...prefs, syncMinutes: 10 }, 121000), false)
  assert.equal(timer.due({ ...prefs, syncMinutes: 10 }, 601000), true)
  // The main process calls started only after recorder and processing guards pass.
  assert.equal(timer.due(prefs, 601000), true)
  timer.started(601000)
  assert.equal(timer.due(prefs, 601001), false)
  assert.equal(timer.due(prefs, 721000), true)
})
