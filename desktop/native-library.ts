import koffi from 'koffi'
import { join } from 'node:path'

export function nativeLibrary(name: string) {
  const bin =
    process.versions.electron && !process.defaultApp
      ? join(process.resourcesPath, 'bin')
      : join(process.cwd(), 'native', 'bin')
  // Configure the codec workers before the first load, even if a window opens first.
  const stack = 2 * 1024 * 1024
  if ((koffi.config().async_stack_size ?? 0) < stack) koffi.config({ async_stack_size: stack })
  return koffi.load(join(bin, name))
}
