import assert from 'node:assert/strict'
import { copyFile, mkdtemp, mkdir, open, readdir, realpath, rm, symlink } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import {
  configureModelFallback,
  installModel,
  listModels,
  resolveLocalModel,
  resolveModel,
} from '../speech/models.js'
import { setModelDetached } from '../speech/model-storage.js'

const filename = 'silero-vad-v6.2-F32.gguf'

async function createSource(source: string) {
  await mkdir(source)
  const file = await open(join(source, filename), 'w')
  try {
    await file.write(Buffer.from('GGUF'))
    await file.truncate(1_241_056)
  } finally {
    await file.close()
  }
}

test('preview borrows validated models without copying or exposing them for deletion', async () => {
  const root = await realpath(await mkdtemp(join(tmpdir(), 'resona-model-fallback-')))
  const source = join(root, 'source')
  const preview = join(root, 'preview')
  try {
    await createSource(source)
    await mkdir(preview)
    configureModelFallback(preview, source)
    assert.equal(await resolveModel(preview, 'silero'), join(source, filename))
    assert.equal(await resolveLocalModel(preview, 'silero'), undefined)
    assert.equal((await listModels(preview)).find((m) => m.id === 'silero')?.borrowed, true)
    await installModel(preview, 'silero', () => {})
    assert.equal(await resolveLocalModel(preview, 'silero'), undefined)
    assert.equal(await resolveModel(join(root, 'other'), 'silero'), undefined)
    if (process.platform !== 'win32') {
      await symlink(join(source, filename), join(preview, filename))
      assert.equal(await resolveLocalModel(preview, 'silero'), undefined)
      await rm(join(preview, filename))
    }
    await symlink(source, join(root, 'alias'), 'junction')
    configureModelFallback(preview, join(root, 'alias'))
    assert.equal(await resolveModel(preview, 'silero'), undefined)
    assert.throws(() => configureModelFallback(preview, preview))
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})

test('disconnecting a borrowed model affects only Test and reconnects without a download', async (t) => {
  const root = await realpath(await mkdtemp(join(tmpdir(), 'resona-model-detach-')))
  t.after(() => rm(root, { recursive: true, force: true }))
  const source = join(root, 'source')
  const preview = join(root, 'preview')
  await createSource(source)
  configureModelFallback(preview, source)

  await setModelDetached(preview, 'silero', true)
  const info = (await listModels(preview)).find((model) => model.id === 'silero')
  assert.equal(info?.installed, false)
  assert.equal(info?.detached, true)
  assert.equal(await resolveModel(preview, 'silero'), undefined)
  assert.equal(await resolveModel(source, 'silero'), join(source, filename))
  assert.deepEqual(await readdir(source), [filename])

  await setModelDetached(preview, 'silero', false)
  assert.equal(await resolveModel(preview, 'silero'), join(source, filename))
  assert.equal(await resolveLocalModel(preview, 'silero'), undefined)
})

test('a detached fallback does not hide a local copy or replace it after removal', async (t) => {
  const root = await realpath(await mkdtemp(join(tmpdir(), 'resona-model-duplicate-')))
  t.after(() => rm(root, { recursive: true, force: true }))
  const source = join(root, 'source')
  const preview = join(root, 'preview')
  await createSource(source)
  await mkdir(preview)
  await copyFile(join(source, filename), join(preview, filename))
  configureModelFallback(preview, source)
  await setModelDetached(preview, 'silero', true)
  assert.equal(await resolveModel(preview, 'silero'), join(preview, filename))

  await rm(join(preview, filename))
  assert.equal(await resolveModel(preview, 'silero'), undefined)
  assert.equal(await resolveModel(source, 'silero'), join(source, filename))
})

test('disconnecting refuses a Test directory redirected to the regular model cache', async (t) => {
  const root = await realpath(await mkdtemp(join(tmpdir(), 'resona-model-link-')))
  t.after(() => rm(root, { recursive: true, force: true }))
  const source = join(root, 'source')
  const preview = join(root, 'preview')
  await createSource(source)
  await symlink(source, preview, 'junction')
  configureModelFallback(preview, source)

  await assert.rejects(setModelDetached(preview, 'silero', true))
  assert.deepEqual(await readdir(source), [filename])
})
