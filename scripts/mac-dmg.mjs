import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { tmpdir } from 'node:os'
import { createRequire } from 'node:module'
import { Resvg } from '@resvg/resvg-js'
import signing from './local-signing.cjs'
import buildChannel from './build-channel.cjs'

// Finder resolves the background alias by volume name. Older Resona images
// may still be mounted when the next installer opens.
const { productName, output, version } = buildChannel()
const bundleName = productName + '.app'
const volume = productName + ' ' + version
const from = resolve(process.argv[2] ?? join(output, 'mac-arm64', bundleName))
const target = resolve(
  process.argv[3] ?? join('release', productName + '-' + version + '-mac-arm64.dmg'),
)
if (process.platform !== 'darwin') throw Error('DMG packaging requires macOS')
if (!target.endsWith('.dmg')) throw Error('The output must be a .dmg file')
const run = (binary, ...args) => execFileSync(binary, args, { stdio: 'inherit' })
const stage = mkdtempSync(join(tmpdir(), 'resona-dmg-'))
try {
  signing.verifyMacBundle(from)
  const bundleVersion = execFileSync(
    'plutil',
    ['-extract', 'CFBundleShortVersionString', 'raw', '-o', '-', join(from, 'Contents', 'Info.plist')],
    { encoding: 'utf8' },
  ).trim()
  if (bundleVersion !== version)
    throw Error(`Expected Resona ${version}, found ${bundleVersion}. Rebuild the app before packaging.`)
  // The source is never altered. Only the staged copy is passed to the packager.
  const app = join(stage, bundleName)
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
  const config = join(stage, 'dmg-settings.py')
  mkdirSync(dirname(target), { recursive: true })
  writeFileSync(
    config,
    // Use dmgbuild's native settings so the opening scroll origin and Finder
    // chrome are explicit. The appdmg JSON format silently ignores those keys.
    `import json
globals().update(json.loads(${JSON.stringify(
      JSON.stringify({
        background,
        format: 'UDZO',
        icon_size: 88,
        text_size: 13,
        ...(existsSync(icon) ? { icon } : {}),
        window_rect: [
          [100, 100],
          [580, 360],
        ],
        show_status_bar: false,
        show_tab_view: false,
        show_toolbar: false,
        show_pathbar: true,
        show_sidebar: false,
        scroll_position: [0, 0],
        arrange_by: null,
        files: [app],
        // Hiding the extension writes FinderInfo to the signed bundle and breaks strict verification.
        hide_extensions: [],
        symlinks: { Applications: '/Applications' },
        icon_locations: {
          [bundleName]: [145, 174],
          Applications: [435, 174],
          // Hidden entries share one position below the canvas. Keeping them
          // out of the horizontal axis avoids shifting the background sideways
          // when Finder has “Show hidden files” enabled.
          ...Object.fromEntries(
            ['.background.tiff', '.DS_Store', '.VolumeIcon.icns', '.fseventsd', '.Trashes'].map(
              (name) => [name, [290, 760]],
            ),
          ),
        },
      }),
    )}))
`,
  )
  // Use electron-builder's pinned dmgbuild directly for complete Finder options.
  // dmgbuild writes .DS_Store without Finder, AppleScript or a GUI session.
  const require = createRequire(import.meta.url)
  const { downloadBuilderToolset } = require('app-builder-lib/out/util/electronGet.js')
  const { withToolsetLock } = require('app-builder-lib/out/util/toolsetLock.js')
  const arch = process.arch === 'arm64' ? 'arm64' : 'x86_64'
  const vendor = await downloadBuilderToolset({
    releaseName: 'dmg-builder@1.2.5',
    filenameWithExt: `dmgbuild-bundle-${arch}-75c8a6c.tar.gz`,
    checksums: {
      'dmgbuild-bundle-arm64-75c8a6c.tar.gz':
        '793404d0c96687e27d5ee40a668d498c92e36a64d6c2906df511031adb33cbeb',
      'dmgbuild-bundle-x86_64-75c8a6c.tar.gz':
        '1664972f9cc2d6e8fce3b63e42cd30078aff602669c5856939c4519921200433',
    },
  })
  await withToolsetLock(() => run(join(vendor, 'dmgbuild'), '-s', config, volume, target))
  run('hdiutil', 'verify', target)
  const mount = join(stage, 'mounted')
  mkdirSync(mount)
  run('hdiutil', 'attach', '-nobrowse', '-readonly', '-mountpoint', mount, target)
  try {
    signing.verifyMacBundle(join(mount, bundleName))
    if (!readFileSync(join(mount, '.background.tiff')).equals(readFileSync(background)))
      throw Error('The disk image contains the wrong installer artwork')
  } finally {
    run('hdiutil', 'detach', mount)
  }
} finally {
  rmSync(stage, { recursive: true, force: true })
}
