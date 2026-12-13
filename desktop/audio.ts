import koffi from 'koffi'
import { join } from 'node:path'

function openCore() {
  const bin =
    process.versions.electron && !process.defaultApp
      ? join(process.resourcesPath, 'bin')
      : join(process.cwd(), 'native', 'bin')
  // Set the codec worker stack before the first Koffi load.
  const stack = 2 * 1024 * 1024
  if ((koffi.config().async_stack_size ?? 0) < stack) koffi.config({ async_stack_size: stack })
  const core = koffi.load(
    join(bin, process.platform === 'win32' ? 'resona_audio.dll' : 'libresona_audio.dylib'),
  )
  return {
    encode: core.func(
      'int32_t resona_encode(const uint8_t *pcm, uint32_t len, uint8_t *out, uint32_t capacity)',
    ),
    decode: core.func(
      'int32_t resona_decode(const uint8_t *flac, uint32_t len, uint8_t *out, uint32_t capacity)',
    ),
    mix: core.func('int32_t resona_mix(uint8_t *target, const uint8_t *pcm, uint32_t len)'),
    peak: core.func('int32_t resona_peak(const uint8_t *pcm, uint32_t len)'),
  }
}
let core: ReturnType<typeof openCore>
function audio() {
  return (core ??= openCore())
}

// Keep coding off the main thread. Each request owns both buffers until the callback.
function codec(op: 'encode' | 'decode', input: Buffer, size: number): Promise<Buffer> {
  if (!Number.isSafeInteger(size) || size <= 0 || size > 960000 + 65536)
    throw Error('Недопустимый размер фрагмента')
  const result = Buffer.alloc(size)
  return new Promise((resolve, reject) => {
    audio()[op].async(
      input,
      input.length,
      result,
      result.length,
      (error: Error | null, len: number) => {
        if (error) return reject(error)
        if (!input.length || len <= 0 || len > result.length)
          return reject(Error('Ошибка обработки звука (' + len + ')'))
        resolve(result.subarray(0, len))
      },
    )
  })
}
export const encode = (pcm: Buffer) => codec('encode', pcm, pcm.length + 65536)
export const decode = (flac: Buffer, samples: number) => codec('decode', flac, samples * 2)
export function mix(target: Buffer, pcm: Buffer) {
  if (pcm.length !== target.length || audio().mix(target, pcm, pcm.length) !== 0)
    throw Error('Не удалось совместить дорожки')
}
export function peak(pcm: Buffer): number {
  return audio().peak(pcm, pcm.length)
}
