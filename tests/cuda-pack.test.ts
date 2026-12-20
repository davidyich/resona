import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtemp, rm } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { cudaBytes, cudaDir, cudaInstalled, verifyCuda, installCuda } from '../speech/cuda-pack'

test('CUDA pack is isolated and missing files cannot be loaded', async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), 'cuda-pack-test-'))
  try {
    assert.equal(cudaBytes, 827248460)
    assert.equal(path.dirname(cudaDir(root)), root)
    assert.equal(cudaInstalled(root), false)
    assert.equal(await verifyCuda(root), false)
    const controller = new AbortController()
    controller.abort()
    await assert.rejects(installCuda(root, () => assert.fail('Unexpected progress'), controller.signal))
    assert.equal(cudaInstalled(root), false)
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})
