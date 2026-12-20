// Run after bundling with RESONA_MODELS pointing to the model directory:
// node --import tsx tests/speech-windows.mjs cuda [path/to/speech-worker.cjs]
import assert from 'node:assert/strict'
import { fork } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { gunzipSync } from 'node:zlib'
import { SpeechProcess } from '../speech/runtime.ts'
import { resolveModel } from '../speech/models.ts'

const backend = process.argv[2] ?? 'cpu'
assert.ok(['cpu', 'vulkan', 'cuda'].includes(backend))
const dir = resolve(process.env.RESONA_MODELS)
const path = await resolveModel(dir, 'gigaam4')
assert.ok(path, 'Missing GigaAM v4 model')
const samples = JSON.parse(readFileSync('assets/voice-test.json', 'utf8'))
const ru = gunzipSync(Buffer.from(samples.ru, 'base64'))
const en = gunzipSync(Buffer.from(samples.en, 'base64'))
const silence = Buffer.alloc(16000)
const mixed = Buffer.concat([ru, silence, en])
const windows = [
  Buffer.concat([mixed, mixed, mixed]).subarray(0, 24 * 32000),
  silence,
  en,
  Buffer.concat([silence, ru]),
  ru,
  Buffer.concat([en, silence]),
  mixed,
  Buffer.concat([en, silence, ru]),
  silence,
  ru,
  mixed,
  en,
]
const worker = new SpeechProcess(
  fork(resolve(process.argv[3] ?? 'dist/speech-worker.cjs'), [], {
    execArgv: [],
    serialization: 'advanced',
    env: { ...process.env, TRANSCRIBE_GIGAAM_NO_KEEP_WARM: '1' },
  }),
)
try {
  const request = {
    op: 'recognize',
    path,
    backend,
    cudaRoot: dir,
    meeting: true,
    language: 'auto',
    model: 'gigaam4',
  }
  const sequential = []
  for (const pcm of windows) sequential.push(await worker.run({ ...request, pcm }))
  assert.ok(sequential[2].length && sequential[4].length)
  assert.notDeepEqual(sequential[2], sequential[4])
  assert.deepEqual(sequential[1], [])
  // The longest fragment is first. Compare every segment and timestamp after
  // out-of-order completion, then repeat with the same warmed sessions.
  for (const order of [windows, windows.toReversed()]) {
    const [pcm, ...following] = order
    let device
    const parallel = await worker.run({ ...request, pcm, following }, undefined, (d) => (device = d))
    assert.ok(device.backend.toLowerCase().startsWith(backend))
    assert.deepEqual(parallel, order === windows ? sequential : sequential.toReversed())
  }
  console.log(backend, 'mixed speech, silence, timestamps and order passed')
} finally {
  await worker.close()
}
