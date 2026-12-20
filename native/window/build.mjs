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

if (process.platform === 'win32') {
  mkdirSync('native/bin', { recursive: true })
  execFileSync(
    'cl.exe',
    [
      '/nologo',
      '/std:c++20',
      '/EHsc',
      '/O2',
      '/MT',
      '/LD',
      '/Fo:native/bin/material.obj',
      'native/window/material.cpp',
      '/link',
      '/OUT:native/bin/resona_window.dll',
      'windowsapp.lib',
      'user32.lib',
      'dwmapi.lib',
      'CoreMessaging.lib',
    ],
    { stdio: 'inherit' },
  )
}
