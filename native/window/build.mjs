import { execFileSync } from 'node:child_process'
import { mkdirSync } from 'node:fs'

if (process.platform === 'darwin') {
  mkdirSync('native/bin', { recursive: true })
  execFileSync(
    'xcrun',
    [
      'clang',
      '-O2',
      '-fobjc-arc',
      '-dynamiclib',
      '-target',
      'arm64-apple-macos13.0',
      '-framework',
      'AppKit',
      '-install_name',
      '@rpath/libresona_window.dylib',
      'native/window/material.m',
      '-o',
      'native/bin/libresona_window.dylib',
    ],
    { stdio: 'inherit' },
  )
}
