import { Readable } from 'node:stream'
import { createHash } from 'node:crypto'
import { createReadStream, existsSync, lstatSync, readdirSync } from 'node:fs'
import { mkdir, mkdtemp, open, readFile, rename, rm, lstat } from 'node:fs/promises'
import path from 'node:path'
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'

const archives = [
  {
    url: 'https://github.com/handy-computer/transcribe.cpp/releases/download/v0.6.0/transcribe-native-0.6.0-windows-x86_64-cuda.tar.gz',
    size: 260549781,
    sha256: '6478edc9fba3c0be3b7c8b53a657624175b61a10acbc3680ec4507f70f855246',
    entries: [
      {
        entry: 'transcribe-native-windows-x86_64-cuda/contract.json',
        dest: 'contract.json',
      },
      {
        entry: 'transcribe-native-windows-x86_64-cuda/ggml-base.dll',
        dest: 'ggml-base.dll',
      },
      {
        entry: 'transcribe-native-windows-x86_64-cuda/ggml-cpu.dll',
        dest: 'ggml-cpu.dll',
      },
      {
        entry: 'transcribe-native-windows-x86_64-cuda/ggml-cuda.dll',
        dest: 'ggml-cuda.dll',
      },
      {
        entry: 'transcribe-native-windows-x86_64-cuda/ggml-vulkan.dll',
        dest: 'ggml-vulkan.dll',
      },
      {
        entry: 'transcribe-native-windows-x86_64-cuda/ggml.dll',
        dest: 'ggml.dll',
      },
      {
        entry: 'transcribe-native-windows-x86_64-cuda/licenses/LICENSE',
        dest: 'licenses/LICENSE',
      },
      {
        entry: 'transcribe-native-windows-x86_64-cuda/licenses/LICENSE-ggml',
        dest: 'licenses/LICENSE-ggml',
      },
      {
        entry: 'transcribe-native-windows-x86_64-cuda/licenses/LICENSE-miniz',
        dest: 'licenses/LICENSE-miniz',
      },
      {
        entry: 'transcribe-native-windows-x86_64-cuda/licenses/LICENSE-silero_vad',
        dest: 'licenses/LICENSE-silero_vad',
      },
      {
        entry: 'transcribe-native-windows-x86_64-cuda/transcribe.dll',
        dest: 'transcribe.dll',
      },
    ],
  },
  {
    url: 'https://developer.download.nvidia.com/compute/cuda/redist/cuda_cudart/windows-x86_64/cuda_cudart-windows-x86_64-12.8.90-archive.zip',
    size: 3037735,
    sha256: '4a39058fd8519444a81cfc7ae055d136f48d1a31ffa41ae255b35b2edd61e13b',
    entries: [
      {
        entry: 'cuda_cudart-windows-x86_64-12.8.90-archive/LICENSE',
        dest: 'licenses/cuda_cudart',
      },
      {
        entry: 'cuda_cudart-windows-x86_64-12.8.90-archive/bin/cudart64_12.dll',
        dest: 'cudart64_12.dll',
      },
    ],
  },
  {
    url: 'https://developer.download.nvidia.com/compute/cuda/redist/libcublas/windows-x86_64/libcublas-windows-x86_64-12.8.4.1-archive.zip',
    size: 563660944,
    sha256: '57a470112cec7e112c95253dde8b3c7184d795dbd92b0bde77a4cb7f8c94c8aa',
    entries: [
      {
        entry: 'libcublas-windows-x86_64-12.8.4.1-archive/LICENSE',
        dest: 'licenses/libcublas',
      },
      {
        entry: 'libcublas-windows-x86_64-12.8.4.1-archive/bin/cublas64_12.dll',
        dest: 'cublas64_12.dll',
      },
      {
        entry: 'libcublas-windows-x86_64-12.8.4.1-archive/bin/cublasLt64_12.dll',
        dest: 'cublasLt64_12.dll',
      },
    ],
  },
]
const files: Record<string, { size: number; sha256: string }> = {
  'contract.json': {
    size: 125,
    sha256: 'fea95537602baea4f855dee07864e39b47aed8942ea28f5968cdf208dda81a0d',
  },
  'ggml-base.dll': {
    size: 712192,
    sha256: 'd8f06a0a82bd0f899d42876c54aca52e1d794bb22bea2850e9d571c275313889',
  },
  'ggml-cpu.dll': {
    size: 862208,
    sha256: 'a0fabf134cb7d755534ae552f8cebd113c0f7a2947d8e5721e43db0b74eea09f',
  },
  'ggml-cuda.dll': {
    size: 261259264,
    sha256: 'e2ec487def48f15f1993c8a562efdf588455f7f66a118538859949b5e0ef866b',
  },
  'ggml-vulkan.dll': {
    size: 43355648,
    sha256: 'a3539192f8c4635b41f5196892a70cf0fed35a738164333f1e7a8f5945807545',
  },
  'ggml.dll': {
    size: 61440,
    sha256: '83dd7e54f74daba793064e72e16773006fc6cdd06cdf65b722e92b5eac4b5583',
  },
  'licenses/LICENSE': {
    size: 1104,
    sha256: 'acef7d1711847656cdeb0007784dbe19bd7fd069767b0b38bd62714c6a8f3159',
  },
  'licenses/LICENSE-ggml': {
    size: 1099,
    sha256: 'bcd8ec749126d45cb06737d0690295d73df4b6e7e194205bcf91190368f27285',
  },
  'licenses/LICENSE-miniz': {
    size: 1184,
    sha256: '0115478d567121238cf6cc1c0c361926cf07a49d9e4c9e66da97fac6a01646b3',
  },
  'licenses/LICENSE-silero_vad': {
    size: 1095,
    sha256: '9cb98d261a9f2dfd347ee43b314343c68fe063ecc7f31514e24b248b1be727c6',
  },
  'transcribe.dll': {
    size: 2636288,
    sha256: 'd9234957f00818c099453f0eb900de385fd12a236349ec602755703cbc82c50a',
  },
  'licenses/cuda_cudart': {
    size: 63021,
    sha256: 'e2c71babfd18a8e69542dd7e9ca018f9caa438094001a58e6bc4d8c999bf0d07',
  },
  'cudart64_12.dll': {
    size: 573952,
    sha256: 'c2c9a9c22a9bcba90e261825968836787b331038047a26770cffb7a583c28344',
  },
  'licenses/libcublas': {
    size: 63021,
    sha256: 'e2c71babfd18a8e69542dd7e9ca018f9caa438094001a58e6bc4d8c999bf0d07',
  },
  'cublas64_12.dll': {
    size: 113716224,
    sha256: '9513540e4ec4c51ee9e7304138c2cc255c29a8c181f9e80c38efa25738becd99',
  },
  'cublasLt64_12.dll': {
    size: 674667520,
    sha256: 'b199d1ff892a81b7fd3d57ba1781549609b41500b36008fef326038393ad46c7',
  },
}

export const cudaBytes = archives.reduce((sum, item) => sum + item.size, 0)
export const cudaDir = (modelsDir: string): string => path.join(modelsDir, 'cuda-0.6.0-12.8.1')
const system32 = path.join(process.env.SystemRoot || 'C:\\Windows', 'System32')
export function cudaSupported(): boolean {
  return (
    process.platform === 'win32' &&
    process.arch === 'x64' &&
    existsSync(path.join(system32, 'nvcuda.dll'))
  )
}
function complete(dir: string): boolean {
  try {
    if (!lstatSync(dir).isDirectory() || lstatSync(dir).isSymbolicLink()) return false
    if (readdirSync(dir).some((name) => name !== 'licenses' && !Object.hasOwn(files, name)))
      return false
    return Object.entries(files).every(([name, info]) => {
      const stat = lstatSync(path.join(dir, name))
      return stat.isFile() && !stat.isSymbolicLink() && stat.size === info.size
    })
  } catch {
    return false
  }
}
export function cudaInstalled(modelsDir: string): boolean {
  return complete(cudaDir(modelsDir))
}
async function verify(dir: string): Promise<boolean> {
  if (!complete(dir)) return false
  try {
    for (const [name, info] of Object.entries(files)) {
      const hash = createHash('sha256')
      for await (const chunk of createReadStream(path.join(dir, name), { highWaterMark: 1024 * 1024 }))
        hash.update(chunk)
      if (hash.digest('hex') !== info.sha256) return false
    }
    return true
  } catch {
    return false
  }
}
/** Check immediately before loading: user data is not a trusted executable location. */
export function verifyCuda(modelsDir: string): Promise<boolean> {
  return verify(cudaDir(modelsDir))
}
const extract = promisify(execFile)
export async function installCuda(
  modelsDir: string,
  onProgress: (fraction: number, speed?: number) => void,
  signal: AbortSignal,
): Promise<void> {
  signal.throwIfAborted()

  if (await verifyCuda(modelsDir)) {
    onProgress(1)
    return
  }
  await mkdir(modelsDir, { recursive: true })
  const temp = await mkdtemp(path.join(modelsDir, '.cuda-install-'))
  const stage = path.join(temp, 'ready')
  let received = 0
  const started = Date.now()
  let published = 0
  try {
    await mkdir(stage)
    for (const [index, archive] of archives.entries()) {
      signal.throwIfAborted()
      const response = await fetch(archive.url, { signal })
      if (!response.ok || !response.body) throw new Error(`CUDA download failed: ${response.status}`)
      const archivePath = path.join(temp, `archive-${index}`)
      const handle = await open(archivePath, 'wx')
      const hash = createHash('sha256')
      let size = 0
      try {
        for await (const chunk of Readable.fromWeb(
          response.body as import('node:stream/web').ReadableStream,
        )) {
          signal.throwIfAborted()
          size += chunk.length
          if (size > archive.size) throw new Error('CUDA archive exceeds pinned size')
          hash.update(chunk)
          await handle.writeFile(chunk)
          received += chunk.length
          const now = Date.now()
          if (now - published > 300) {
            onProgress(
              Math.min(received / cudaBytes, 0.99),
              received / Math.max((now - started) / 1000, 0.001),
            )
            published = now
          }
        }
      } finally {
        await handle.close()
      }
      if (size !== archive.size || hash.digest('hex') !== archive.sha256)
        throw new Error('CUDA archive verification failed')
      const unpack = path.join(temp, `unpack-${index}`)
      await mkdir(unpack)
      // Only fixed, pinned entries are passed to the OS supplied extractor.
      await extract(
        process.platform === 'win32' ? path.join(system32, 'tar.exe') : '/usr/bin/tar',
        ['-xf', archivePath, '-C', unpack, ...archive.entries.map((e) => e.entry)],
        { signal, windowsHide: true },
      )
      for (const item of archive.entries) {
        const source = path.join(unpack, item.entry)
        const stat = await lstat(source)
        if (!stat.isFile() || stat.isSymbolicLink()) throw new Error('Invalid CUDA archive entry')
        const destination = path.join(stage, item.dest)
        await mkdir(path.dirname(destination), { recursive: true })
        await rename(source, destination)
      }
    }
    signal.throwIfAborted()
    if (!(await verify(stage))) throw new Error('CUDA runtime verification failed')
    const contract = JSON.parse(await readFile(path.join(stage, 'contract.json'), 'utf8'))
    if (
      contract.header_hash !== 'bbf5386cbd965136' ||
      contract.version !== '0.6.0' ||
      !contract.backends.includes('cuda')
    )
      throw new Error('CUDA contract mismatch')
    signal.throwIfAborted()
    // Never overwrite an existing installation or unrelated model data.
    if (existsSync(cudaDir(modelsDir)))
      throw new Error('Remove the damaged CUDA pack before reinstalling')
    await rename(stage, cudaDir(modelsDir))
    onProgress(1)
  } finally {
    await rm(temp, { recursive: true, force: true, maxRetries: 4 })
  }
}
