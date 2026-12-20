import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const version = process.argv[2]
if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error('Expected stable version')
const stage = resolve('release')
const run = (bin, args) => execFileSync(bin, args, { encoding: 'utf8' }).trim()
if (process.platform !== 'darwin')
  throw Error('Final DMG and macOS signature verification requires macOS')
const unpacked = mkdtempSync(join(tmpdir(), 'resona-mac-check-'))
try {
  run('ditto', ['-x', '-k', join(stage, `Resona-${version}-mac-arm64.zip`), unpacked])
  const bundle = join(unpacked, 'Resona.app')
  run('node', ['-e', 'require("./scripts/local-signing.cjs").verifyMacBundle(process.argv[1])', bundle])
  const dmg = join(stage, `Resona-${version}-mac-arm64.dmg`)
  run('hdiutil', ['verify', dmg])
  const mount = join(unpacked, 'mounted')
  mkdirSync(mount)
  run('hdiutil', ['attach', '-nobrowse', '-readonly', '-mountpoint', mount, dmg])
  try {
    const mounted = join(mount, 'Resona.app')
    run('node', [
      '-e',
      'require("./scripts/local-signing.cjs").verifyMacBundle(process.argv[1])',
      mounted,
    ])
    for (const path of [bundle, mounted]) {
      const plist = join(path, 'Contents', 'Info.plist')
      if (
        run('plutil', ['-extract', 'CFBundleShortVersionString', 'raw', '-o', '-', plist]) !==
          version ||
        run('plutil', ['-extract', 'CFBundleIdentifier', 'raw', '-o', '-', plist]) !==
          'run.devos.resona'
      )
        throw Error('Wrong macOS release identity')
    }
  } finally {
    run('hdiutil', ['detach', mount])
  }
  for (const ext of ['zip', 'dmg']) {
    const file = 'Resona-' + version + '-mac-arm64.' + ext
    const sha = createHash('sha256')
      .update(readFileSync(join(stage, file)))
      .digest('hex')
    console.log('Verified macOS package: ' + sha + '  ' + file)
  }
} finally {
  rmSync(unpacked, { recursive: true, force: true })
}
