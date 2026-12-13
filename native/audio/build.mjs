import { spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, renameSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const source = fileURLToPath(new URL('.', import.meta.url))
const root = fileURLToPath(new URL('../../', import.meta.url))
const nativeBin = fileURLToPath(new URL('../bin/', import.meta.url))
const tools = join(root, '.artifacts', 'rust')
const localCargoHome = join(tools, 'cargo')
const localCargo = join(localCargoHome, 'bin', process.platform === 'win32' ? 'cargo.exe' : 'cargo')
const targetDirectory = join(tools, 'target')

try {
  const args = process.argv.slice(2)
  const cross = args.length === 2 && args[0] === '--target' && args[1] === 'x86_64-pc-windows-gnullvm'
  if ((args.length && !cross) || (cross && process.platform !== 'darwin')) {
    throw new Error(
      'Usage: node native/audio/build.mjs [--target x86_64-pc-windows-gnullvm (macOS only)]',
    )
  }

  let target
  if (cross) target = 'x86_64-pc-windows-gnullvm'
  else if (process.platform === 'darwin') target = 'aarch64-apple-darwin'
  else if (process.platform === 'win32') target = 'x86_64-pc-windows-msvc'
  else throw new Error('Build the Resona audio library on macOS or Windows.')

  const windows = target.includes('windows')
  const name = windows ? 'resona_audio.dll' : 'libresona_audio.dylib'
  const output = cross ? join(nativeBin, 'win') : nativeBin
  const env = { ...process.env }
  // Rust embeds source paths in panic locations. Keep build-machine names out of binaries.
  const mappings = [...new Set([root, env.CARGO_HOME, env.HOME, env.USERPROFILE].filter(Boolean))]
    .sort((a, b) => a.length - b.length)
    .map((path) => '--remap-path-prefix=' + path.replace(/[\\/]$/, '') + '=/build')
  const flags =
    env.CARGO_ENCODED_RUSTFLAGS?.split('\x1f') ?? env.RUSTFLAGS?.split(/\s+/).filter(Boolean) ?? []
  env.CARGO_ENCODED_RUSTFLAGS = [...flags, ...mappings].join('\x1f')
  const usingLocalCargo = existsSync(localCargo)
  if (usingLocalCargo) {
    env.CARGO_HOME ??= localCargoHome
    env.RUSTUP_HOME ??= join(tools, 'rustup')
  }

  if (cross) {
    env.CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER ??= join(
      tools,
      'llvm',
      'bin',
      'x86_64-w64-mingw32-clang',
    )
  }

  const result = spawnSync(
    usingLocalCargo ? localCargo : 'cargo',
    ['build', '--locked', '--release', '--target', target, '--target-dir', targetDirectory],
    { cwd: source, env, stdio: 'inherit' },
  )
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(`Cargo failed with status ${result.status}`)

  mkdirSync(output, { recursive: true })
  const destination = join(output, name)
  const temporary = `${destination}.${process.pid}.tmp`
  try {
    copyFileSync(join(targetDirectory, target, 'release', name), temporary)
    renameSync(temporary, destination)
  } finally {
    rmSync(temporary, { force: true })
  }
  console.log(`Built native/bin/${cross ? 'win/' : ''}${name}`)
} catch (error) {
  console.error(error.message)
  process.exitCode = 1
}
