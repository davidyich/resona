import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const source = fileURLToPath(new URL('.', import.meta.url))
const destination = fileURLToPath(new URL('../bin/', import.meta.url))

function run(program, args, cwd, quiet = false) {
  const result = spawnSync(program, args, {
    cwd,
    ...(quiet ? { encoding: 'utf8' } : { stdio: 'inherit' }),
  })
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(`${program} failed with status ${result.status}`)
  return result.stdout
}

function buildMac(directory, name) {
  run(
    'xcrun',
    [
      'swiftc',
      '-O',
      '-swift-version',
      '5',
      '-parse-as-library',
      '-target',
      'arm64-apple-macos13.0',
      '-module-cache-path',
      join(directory, 'swift-modules'),
      '-Xlinker',
      '-sectcreate',
      '-Xlinker',
      '__TEXT',
      '-Xlinker',
      '__info_plist',
      '-Xlinker',
      join(source, 'Info.plist'),
      join(source, 'Capture.swift'),
      '-o',
      name,
    ],
    directory,
  )
}

function buildWindows(directory, name) {
  const args = [
    '/nologo',
    '/std:c++17',
    '/EHsc',
    '/O2',
    '/MT',
    '/W4',
    join(source, 'capture_win.cpp'),
    `/Fe:${name}`,
    '/link',
    '/MACHINE:X64',
    'mmdevapi.lib',
    'ole32.lib',
    'user32.lib',
  ]
  if (process.env.VSCMD_ARG_TGT_ARCH?.toLowerCase() === 'x64') {
    run('cl.exe', args, directory)
    return
  }

  const vswhere = join(
    process.env['ProgramFiles(x86)'] ?? 'C:\\Program Files (x86)',
    'Microsoft Visual Studio',
    'Installer',
    'vswhere.exe',
  )
  const installation = run(
    vswhere,
    [
      '-latest',
      '-products',
      '*',
      '-requires',
      'Microsoft.VisualStudio.Component.VC.Tools.x86.x64',
      '-property',
      'installationPath',
    ],
    directory,
    true,
  ).trim()
  if (!installation)
    throw new Error('Install Visual Studio Build Tools with Desktop development with C++.')
  const environment = join(installation, 'VC', 'Auxiliary', 'Build', 'vcvars64.bat')
  const quote = (value) => '"' + value.replaceAll('%', '%%') + '"'
  writeFileSync(
    join(directory, 'compile.cmd'),
    [
      '@echo off',
      `call ${quote(environment)}`,
      'if errorlevel 1 exit /b 1',
      `cl.exe ${args.map(quote).join(' ')}`,
      'exit /b %errorlevel%',
      '',
    ].join('\r\n'),
  )
  run('cmd.exe', ['/d', '/c', 'compile.cmd'], directory)
}

try {
  if (process.platform !== 'darwin' && process.platform !== 'win32') {
    throw new Error('Build capture on macOS or Windows.')
  }
  mkdirSync(destination, { recursive: true })
  const directory = mkdtempSync(join(destination, '.capture-'))
  const name = process.platform === 'win32' ? 'capture.exe' : 'capture'
  try {
    if (process.platform === 'darwin') buildMac(directory, name)
    else buildWindows(directory, name)
    renameSync(join(directory, name), join(destination, name))
    console.log(`Built native/bin/${name}`)
  } finally {
    rmSync(directory, { recursive: true, force: true })
  }
} catch (error) {
  console.error(error.message)
  process.exitCode = 1
}
