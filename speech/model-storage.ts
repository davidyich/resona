import { constants } from 'node:fs'
import { lstat, mkdir, open, unlink, writeFile } from 'node:fs/promises'
import { dirname, join, resolve } from 'node:path'
import type { LocalModelId } from './types.js'

export async function isModelFile(path: string, bytes: number): Promise<boolean> {
  try {
    if (!(await lstat(dirname(path))).isDirectory() || !(await lstat(path)).isFile()) return false
    const file = await open(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0))
    try {
      const info = await file.stat()
      if (!info.isFile() || info.size !== bytes) return false
      const magic = Buffer.alloc(4)
      await file.read(magic, 0, magic.length, 0)
      return magic.toString() === 'GGUF'
    } finally {
      await file.close()
    }
  } catch (error) {
    if (error instanceof Error && 'code' in error && error.code === 'ENOENT') return false
    throw error
  }
}

// Only the Test directory is writable. Workers read the same per-model
// opt-outs from disk after a restart, including the VAD and diarizer workers.
const modelFallbacks = new Map<string, string>()

export function configureModelFallback(dir: string, sourceDir: string): void {
  const target = resolve(dir)
  const source = resolve(sourceDir)
  if (target === source) throw new Error('Model fallback must use a separate directory')
  modelFallbacks.set(target, source)
}

export function modelFallbackFor(dir: string) {
  return modelFallbacks.get(resolve(dir))
}

const marker = (dir: string, id: LocalModelId) => join(dir, '.detached-' + id)

export async function isDetached(dir: string, id: LocalModelId) {
  try {
    return (await lstat(marker(dir, id))).isFile()
  } catch (error) {
    if (error instanceof Error && 'code' in error && error.code === 'ENOENT') return false
    throw error
  }
}

export async function setModelDetached(dir: string, id: LocalModelId, detached: boolean) {
  if (!modelFallbackFor(dir)) throw new Error('Missing model fallback')
  await mkdir(dir, { recursive: true, mode: 0o700 })
  if (!(await lstat(dir)).isDirectory()) throw new Error('Invalid model directory')
  if ((await isDetached(dir, id)) === detached) return
  const path = marker(dir, id)
  if (detached) await writeFile(path, '', { flag: 'wx', mode: 0o600 })
  else await unlink(path)
}
