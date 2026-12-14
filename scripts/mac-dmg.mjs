import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { tmpdir } from 'node:os'
import { createRequire } from 'node:module'
import { Resvg } from '@resvg/resvg-js'
import signing from './local-signing.cjs'

const { version } = JSON.parse(readFileSync('package.json', 'utf8'))
const from = resolve(process.argv[2] ?? 'release/mac.noindex/mac-arm64/Resona.app')
const target = resolve(process.argv[3] ?? join('release', 'Resona-' + version + '-mac-arm64.dmg'))
if (process.platform !== 'darwin') throw Error('DMG packaging requires macOS')
if (!target.endsWith('.dmg')) throw Error('The output must be a .dmg file')
const run = (binary, ...args) => execFileSync(binary, args, { stdio: 'inherit' })
const stage = mkdtempSync(join(tmpdir(), 'resona-dmg-'))
try {
  signing.verifyMacBundle(from)
  // The source is never altered. Only the staged copy is passed to the packager.
  const app = join(stage, 'Resona.app')
  run('ditto', from, app)
  const resources = join(stage, 'resources')
  mkdirSync(resources)
  const artwork = readFileSync(new URL('../build/dmg-background.svg', import.meta.url), 'utf8')
  const images = [1, 2].map((scale) => {
    const file = join(resources, scale === 1 ? 'background.png' : 'background@2x.png')
    writeFileSync(file, new Resvg(artwork, { fitTo: { mode: 'zoom', value: scale } }).render().asPng())
    run('sips', '-s', 'dpiWidth', String(72 * scale), '-s', 'dpiHeight', String(72 * scale), file)
    return file
  })
  const background = join(resources, 'background.tiff')
  run('tiffutil', '-cathidpicheck', ...images, '-out', background)
  const icon = join(app, 'Contents', 'Resources', 'icon.icns')
  const config = join(stage, 'dmg.json')
  mkdirSync(dirname(target), { recursive: true })
  writeFileSync(
    config,
    JSON.stringify(
      {
        extends: null,
        appId: 'run.devos.resona',
        productName: 'Resona',
        directories: { output: dirname(target), buildResources: resources },
        mac: { identity: null, notarize: false, ...(existsSync(icon) ? { icon } : {}) },
        dmg: {
          title: 'Resona',
          artifactName: target.split('/').pop(),
          background,
          format: 'UDZO',
          writeUpdateInfo: false,
          sign: false,
          iconSize: 112,
          iconTextSize: 14,
          window: { width: 680, height: 460 },
          contents: [
            { x: 175, y: 240, type: 'file', path: app, name: 'Resona.app' },
            { x: 505, y: 240, type: 'link', path: '/Applications', name: 'Applications' },
          ],
        },
      },
      null,
      2,
    ),
  )
  // electron-builder's pinned dmgbuild writes the Finder .DS_Store directly.
  // It needs no Finder, AppleScript, Apple Events permission or GUI session in CI.
  const require = createRequire(import.meta.url)
  run(
    process.execPath,
    require.resolve('electron-builder/cli.js'),
    '--prepackaged',
    app,
    '--mac',
    'dmg',
    '--arm64',
    '--publish',
    'never',
    '--config',
    config,
  )
  run('hdiutil', 'verify', target)
  run('codesign', '--verify', '--deep', '--strict', from)
} finally {
  rmSync(stage, { recursive: true, force: true })
}
