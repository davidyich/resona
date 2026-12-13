import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, symlinkSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { tmpdir } from 'node:os'

const { version } = JSON.parse(readFileSync('package.json', 'utf8'))
const from = resolve(process.argv[2] ?? 'release/mac-arm64/Resona.app')
const target = resolve('release', 'Resona-' + version + '-mac-arm64.dmg')
const run = (binary, ...args) => execFileSync(binary, args, { stdio: 'inherit' })
const stage = mkdtempSync(join(tmpdir(), 'resona-dmg-'))
try {
  run('codesign', '--verify', '--deep', '--strict', from)
  run('ditto', from, join(stage, 'Resona.app'))
  symlinkSync('/Applications', join(stage, 'Applications'))
  run('hdiutil', 'create', '-volname', 'Resona', '-srcfolder', stage, '-format', 'UDZO', '-ov', target)
  run('hdiutil', 'verify', target)
} finally {
  rmSync(stage, { recursive: true, force: true })
}
