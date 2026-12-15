import { test } from 'node:test'
import { strict as assert } from 'node:assert'
import { fork } from 'node:child_process'
import { getEventListeners } from 'node:events'
import { ProcessLost, shutdown, SpeechProcess } from '../speech/runtime'

test(
  'A disconnected speech worker releases its request, cancellation handler and shutdown barrier',
  { timeout: 8000 },
  async (t) => {
    const child = fork('speech-fixture', [], {
      execArgv: [
        '-e',
        'process.on("message", () => {}); process.on("disconnect", () => process.exit(0))',
      ],
      stdio: ['ignore', 'ignore', 'ignore', 'ipc'],
    })
    t.after(() => {
      if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL')
    })
    const worker = new SpeechProcess(child)
    const controller = new AbortController()
    const pending = worker.run(
      { op: 'open', dir: '', silence: false, separate: false },
      controller.signal,
    )
    child.disconnect()
    await assert.rejects(pending, ProcessLost)
    await Promise.all([worker.close(), shutdown()])
    assert.equal(getEventListeners(controller.signal, 'abort').length, 0)
    assert.equal(worker.alive, false)
    assert.ok(child.exitCode !== null || child.signalCode !== null)
  },
)
