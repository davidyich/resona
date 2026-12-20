import { mkdirSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
mkdirSync('native/bin', { recursive: true })
const run = (bin, args) => execFileSync(bin, args, { stdio: 'inherit' })
if (process.platform === 'darwin')
  run('xcrun', [
    'swiftc',
    '-O',
    '-target',
    'arm64-apple-macos13.0',
    '-module-cache-path',
    'native/bin/ModuleCache',
    'native/keys/Keys.swift',
    'native/keys/Insertion.swift',
    '-o',
    'native/bin/keys',
  ])
else if (process.platform === 'win32')
  run('cl', [
    '/nologo',
    '/std:c++17',
    '/EHsc',
    '/MT',
    '/O2',
    '/Fo:native/bin/keys.obj',
    'native/keys/Keys.cpp',
    '/Fe:native/bin/keys.exe',
    'user32.lib',
  ])
else throw Error('Build on Apple Silicon or Windows x64')
