// Build an isolated arm64 .app. Signed Test builds use the same certificate checks locally and in CI.
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import {
  appendFileSync,
  copyFileSync,
  cpSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { basename, dirname, isAbsolute, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import buildChannel from '../../scripts/build-channel.cjs'
import { packagedNotices, nativeNotice, noticeNames, writeNotices } from './snapshot-licenses.mjs'

const root = fileURLToPath(new URL('../../', import.meta.url))
const [channel, option, input, ...extra] = process.argv.slice(2)
if (
  !['Test', 'Stable'].includes(channel) ||
  (option &&
    ![
      '--ci',
      '--signed-local',
      '--reuse-local-target',
      '--dev',
      '--verify',
      '--check-inputs',
      '--stage-metal',
      '--stage-metal-cross',
      '--test-metal',
    ].includes(option)) ||
  (input && !['--check-inputs', '--verify'].includes(option)) ||
  (option === '--verify' && !input) ||
  (['--reuse-local-target', '--dev'].includes(option) && channel !== 'Test') ||
  extra.length
)
  throw Error(
    'Usage: node rust/tools/package-mac.mjs Test|Stable [--ci | --signed-local | --dev (Test) | --reuse-local-target (Test) | --verify bundle | --check-inputs [speech-directory] | --stage-metal | --stage-metal-cross | --test-metal]',
  )
const test = channel === 'Test'
const ci = option === '--ci'
const signedBuild = ci || option === '--signed-local'
const beta = readFileSync(join(root, 'rust/desktop/Cargo.toml'), 'utf8').match(
  /^version = "([^"]+)"/m,
)[1]
const base = buildChannel(test ? { RESONA_TEST_VERSION: beta } : {})
const { version } = base
const icon = test ? 'dist/icon-gpui' : base.icon
const productName = test ? 'Resona Test GPUI' : base.productName
const appId = test ? 'run.devos.resona.test.gpui' : base.appId
const notes = join(root, 'releases', 'v' + version + '.md')
if (
  (signedBuild || (option === '--verify' && process.env.RESONA_TEST_VERSION)) &&
  (process.env.RESONA_TEST_VERSION || '') !== (test ? beta : '')
)
  throw Error('The requested version does not match the Rust build channel')
const manifest = JSON.parse(readFileSync(join(root, 'rust/crates/audio/src/speech/bundles.json')))[
  'darwin-arm64-metal'
]
const speech = input ? resolve(input) : join(root, 'node_modules/@transcribe-cpp/darwin-arm64-metal')
const target = 'aarch64-apple-darwin'
const helpers = ['keys', 'capture', 'ffmpeg', 'libresona_window.dylib']
const programs = [productName, 'resona-cli', 'resona-read', 'resona-tinyasr']
const notices = [...noticeNames, 'GPUI-LICENSE-APACHE', 'GPUI-Apple-LICENSE-APACHE']
const run = (binary, ...args) => execFileSync(binary, args, { cwd: root, stdio: 'inherit' })
const copy = (src, dest) => {
  if (!lstatSync(src).isFile()) throw Error('Expected regular input ' + src)
  mkdirSync(dirname(dest), { recursive: true })
  copyFileSync(src, dest)
}

// Keep the registry and Cargo.lock intact. GPUI's build.rs searches for a
// sibling gpui/src before generating the scene bindings for shaders.metal.
function stageMetal(cross) {
  const { packages, resolve: graph } = JSON.parse(
    execFileSync(
      'cargo',
      [
        'metadata',
        '--format-version',
        '1',
        '--manifest-path',
        'rust/Cargo.toml',
        '--locked',
        '--filter-platform',
        target,
      ],
      { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 },
    ),
  )
  // The macOS platform, not just the shared Apple renderer, must opt in.
  // NoopTextSystem accepts fonts and creates a window with no visible text.
  const mac = packages.find((pkg) => pkg.name === 'gpui_platform_macos')
  if (!graph.nodes.find((node) => node.id === mac?.id)?.features.includes('font-kit'))
    throw Error('GPUI on macOS requires the font-kit text backend')
  const sources = ['gpui', 'gpui_platform_apple'].map((name) => {
    const pkg = packages.find((p) => p.name === name && p.version === '0.3.0')
    if (pkg?.source !== 'registry+https://github.com/rust-lang/crates.io-index')
      throw Error('Expected ' + name + ' 0.3.0 from the registry')
    return dirname(pkg.manifest_path)
  })
  const tools = join(root, 'rust/tools')
  const hash = createHash('sha256')
  for (const name of [
    'package-mac.mjs',
    'gpui-core.patch',
    'gpui-metal.patch',
    'scroll-effects.rs',
    'popup-motion.rs',
    'effects.rs',
    'metal-effects.rs',
    'metal-effects.metal',
    'metal-tests.rs',
    'metal-region.rs',
  ])
    hash.update(readFileSync(join(tools, name)))
  const dir = 'rust/target/' + (cross ? 'metal-cross-' : 'metal-') + hash.digest('hex').slice(0, 16)
  const stage = join(root, dir)
  const ready = join(stage, 'applied')
  if (!existsSync(ready)) {
    // Test and Stable may start concurrently. Never patch a directory that
    // another build can already see through Cargo's paths override.
    mkdirSync(dirname(stage), { recursive: true })
    const scratch = mkdtempSync(stage + '.preparing-')
    try {
      prepareMetal(scratch, tools, sources, cross)
      try {
        renameSync(scratch, stage)
      } catch (error) {
        if (!existsSync(ready)) throw error
      }
    } finally {
      if (existsSync(scratch)) rmSync(scratch, { recursive: true })
    }
  }
  const parts = cross ? ['gpui'] : ['gpui', 'apple']
  const paths = 'paths=' + JSON.stringify(parts.map((part) => join(stage, part).replaceAll('\\', '/')))
  return { dir, paths }
}

function prepareMetal(stage, tools, sources, cross) {
  const dir = relative(root, stage).replaceAll('\\', '/')
  const core = join(stage, 'gpui')
  const apple = join(stage, 'apple')
  for (const [source, part, patch] of [
    [sources[0], 'gpui', 'gpui-core'],
    [sources[1], 'apple', 'gpui-metal'],
  ]) {
    for (const file of [
      'Cargo.toml',
      'LICENSE-APACHE',
      'build.rs',
      'src',
      ...(part === 'gpui' ? ['resources', 'README.md'] : []),
    ]) {
      if (file === 'build.rs' && !existsSync(join(source, file))) continue
      cpSync(join(source, file), join(stage, part, file), { recursive: true })
    }
    run('git', 'apply', '--no-index', '--directory=' + dir + '/' + part, join(tools, patch + '.patch'))
  }
  copy(join(tools, 'scroll-effects.rs'), join(core, 'src/resona.rs'))
  copy(join(tools, 'popup-motion.rs'), join(core, 'src/resona_popup.rs'))
  for (const file of ['effects.rs', 'metal-effects.rs', 'metal-tests.rs', 'metal-region.rs'])
    copy(join(tools, file), join(apple, 'src', file))
  appendFileSync(
    join(apple, 'src/shaders.metal'),
    '\n' + readFileSync(join(tools, 'metal-effects.metal'), 'utf8'),
  )
  if (cross) {
    // Only for the Windows-hosted type check. Enable GPUI's unmodified
    // runtime_shaders source generator without invoking xcrun on Windows.
    const gate = 'cfg(any(target_os = "macos", target_os = "ios"))'
    const build = join(apple, 'build.rs')
    const manifest = join(apple, 'Cargo.toml')
    writeFileSync(build, readFileSync(build, 'utf8').replaceAll('#[' + gate + ']', ''))
    writeFileSync(
      manifest,
      readFileSync(manifest, 'utf8').replaceAll(
        "[target.'" + gate + "'.build-dependencies.",
        '[build-dependencies.',
      ),
    )
  }
  // Test the production shader functions and the renderer without an
  // AppKit window, production profile or access to the user's desktop.
  // Keep the hashed GPUI path outside the test workspace. Otherwise Cargo
  // can reuse a previous stage's gpui/src metadata in the shared target dir
  // even when the Metal scene layout changed.
  appendFileSync(join(apple, 'Cargo.toml'), '\n[workspace]\n[profile.dev]\ndebug = 0\n')
  copy(join(root, 'rust/Cargo.lock'), join(apple, 'Cargo.lock'))
  writeFileSync(join(stage, 'applied'), 'gpui 0.3.0\n')
}

// Xcode 26 ships its offline Metal compiler as a separate download. Use
// GPUI's embedded source path on runners without that Xcode component.
function shaderFeatures() {
  if (signedBuild) return ['runtime_shaders']
  const result = spawnSync('/usr/bin/xcrun', ['-sdk', 'macosx', 'metal', '--version'], {
    stdio: 'ignore',
  })
  return result.status === 0 ? [] : ['runtime_shaders']
}

if (option === '--test-metal') {
  if (process.platform !== 'darwin' || process.arch !== 'arm64')
    throw Error('Run Metal tests on Apple Silicon')
  const { dir } = stageMetal(false)
  // The host is arm64. Share the workspace test dependencies instead of
  // recompiling a second set in the temporary Metal workspace.
  run(
    'cargo',
    'test',
    '--manifest-path',
    join(dir, 'apple/Cargo.toml'),
    '--target-dir',
    join(root, 'rust/target'),
    '--config',
    'paths=' + JSON.stringify([join(root, dir, 'gpui')]),
    '-p',
    'gpui_platform_apple',
    '--features',
    ['test-support', ...shaderFeatures()].join(','),
    '--lib',
    'resona_pixels',
  )
  process.exit(0)
}

if (option === '--stage-metal' || option === '--stage-metal-cross') {
  console.log(JSON.stringify(stageMetal(option === '--stage-metal-cross')))
  process.exit(0)
}

function checkSpeech(dir) {
  for (const prefix of ['', 'licenses/']) {
    const subdir = join(dir, prefix)
    if (!lstatSync(subdir).isDirectory()) throw Error('Expected a regular Metal runtime directory')
    for (const name of readdirSync(subdir)) {
      if (prefix === '' && name === 'licenses') continue
      if (!Object.hasOwn(manifest, prefix + name)) throw Error('Unexpected Metal runtime file ' + name)
    }
  }
  for (const [file, pin] of Object.entries(manifest)) {
    const path = join(dir, file)
    const data = readFileSync(path)
    if (
      !lstatSync(path).isFile() ||
      data.length !== pin.size ||
      createHash('sha256').update(data).digest('hex') !== pin.sha256
    )
      throw Error('Unexpected Metal runtime input ' + file)
    // 64-bit little-endian Mach-O, CPU_TYPE_ARM64, MH_DYLIB.
    if (
      file.endsWith('.dylib') &&
      (data.readUInt32LE(0) !== 0xfeedfacf ||
        data.readUInt32LE(4) !== 0x0100000c ||
        data.readUInt32LE(12) !== 6)
    )
      throw Error('Expected arm64 Mach-O dylib ' + file)
  }
  const abi = JSON.parse(readFileSync(join(dir, 'contract.json')))
  if (
    abi.version !== '0.6.0' ||
    abi.header_hash !== 'bbf5386cbd965136' ||
    !abi.backends.includes('metal')
  )
    throw Error('Unexpected transcribe.cpp ABI')
}

// Apple ignores any fourth numeric component of CFBundleVersion. Test has
// its own identifier; fold major/minor into the first field so that each
// beta iteration is ordered, even when the patch number changes.
const [shortVersion, iteration] = version.split('-beta.')
const [major, minor, patch] = shortVersion.split('.').map(Number)
if (
  !/^(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}$/.test(shortVersion) ||
  [major, minor, patch, Number(iteration ?? 0)].some((n) => n > 65535) ||
  test !== Boolean(iteration)
)
  throw Error('Unsupported native version')
const buildVersion = test ? [major * 65536 + minor, patch, iteration].join('.') : shortVersion
const audio = { 'com.apple.security.device.audio-input': true }
const info = {
  CFBundleDisplayName: productName,
  CFBundleName: productName,
  CFBundleExecutable: productName,
  CFBundleIdentifier: appId,
  CFBundleIconFile: 'icon.icns',
  CFBundlePackageType: 'APPL',
  CFBundleShortVersionString: shortVersion,
  CFBundleVersion: buildVersion,
  ResonaVersion: version,
  CFBundleDevelopmentRegion: 'en',
  CFBundleLocalizations: ['ru', 'en'],
  LSApplicationCategoryType: 'public.app-category.productivity',
  LSMinimumSystemVersion: '13.0.0',
  NSPrincipalClass: 'NSApplication',
  NSHighResolutionCapable: true,
  NSMicrophoneUsageDescription: 'For your voice in meetings, notes and dictation.',
  NSAudioCaptureUsageDescription: 'For a separate audio track from the computer or a selected app.',
  NSScreenCaptureUsageDescription: 'For system audio during meetings. Screen images are never saved.',
}
function signingArgs() {
  if (!signedBuild) return ['--sign', '-']
  const identity = process.env.CSC_NAME?.trim()
  const keychain = process.env.CSC_KEYCHAIN
  if (
    process.env.RESONA_SIGN_MAC_LOCAL !== '1' ||
    identity !== signing.releaseCertificate ||
    !keychain ||
    !isAbsolute(keychain) ||
    !lstatSync(keychain, { throwIfNoEntry: false })?.isFile()
  )
    throw Error('A configured Resona signing identity and keychain are required for signed builds')
  return ['--sign', identity, '--keychain', keychain, '--timestamp=none']
}

function sign(file, args, entitlements) {
  // Never include the invocation, keychain path or security output in a CI error.
  const result = spawnSync(
    '/usr/bin/codesign',
    ['--force', ...args, ...(entitlements ? ['--entitlements', entitlements] : []), file],
    { stdio: 'ignore', timeout: 120_000 },
  )
  if (result.status !== 0) throw Error('Failed to sign ' + basename(file))
}

function checkSignature(file, requiresAudio, bundle = false) {
  const requirements = bundle ? ['identifier "' + appId + '"'] : []
  if (signedBuild || option === '--verify') {
    if (!/^[0-9A-F]{40}$/.test(signing.releaseCertificate))
      throw Error('Missing signing certificate pin')
    requirements.push('certificate leaf = H"' + signing.releaseCertificate + '"')
  }
  run(
    '/usr/bin/codesign',
    '--verify',
    '--strict',
    ...(bundle ? ['--deep'] : []),
    ...(requirements.length ? ['-R=' + requirements.join(' and ')] : []),
    file,
  )
  const raw = execFileSync('/usr/bin/codesign', ['--display', '--entitlements', ':-', file], {
    stdio: ['ignore', 'pipe', 'pipe'],
  })
  const actual = raw.length
    ? JSON.parse(execFileSync('plutil', ['-convert', 'json', '-o', '-', '-'], { input: raw }))
    : {}
  if (
    Object.keys(actual).length !== Number(requiresAudio) ||
    (requiresAudio && actual['com.apple.security.device.audio-input'] !== true)
  )
    throw Error('Unexpected signed entitlements on ' + file)
}

function verifyBundle(bundle) {
  if (!lstatSync(bundle).isDirectory() || basename(bundle) !== productName + '.app')
    throw Error('Unexpected application bundle')
  const contents = join(bundle, 'Contents')
  const resources = join(contents, 'Resources')
  const runtime = join(resources, 'speech')
  checkSignature(bundle, true, true)
  const signed = JSON.parse(
    execFileSync('plutil', ['-convert', 'json', '-o', '-', join(contents, 'Info.plist')]),
  )
  for (const [key, value] of Object.entries(info))
    if (JSON.stringify(signed[key]) !== JSON.stringify(value))
      throw Error('Unexpected bundle key ' + key)
  for (const [dir, names] of [
    [join(contents, 'MacOS'), programs],
    [join(resources, 'bin'), helpers],
  ]) {
    if (!lstatSync(dir).isDirectory() || readdirSync(dir).length !== names.length)
      throw Error('Unexpected executable inventory')
    for (const name of names) {
      const path = join(dir, name)
      const stat = lstatSync(path)
      if (!stat.isFile() || (!name.endsWith('.dylib') && !(stat.mode & 0o111)))
        throw Error('Not a regular executable ' + name)
      run('lipo', path, '-verify_arch', 'arm64')
      checkSignature(path, name === productName || name === 'capture')
    }
  }
  checkSpeech(runtime)
  for (const name of Object.keys(manifest)) {
    // The Rust loader checks the entire pinned image, including its original signature.
    if (name.endsWith('.dylib')) run('/usr/bin/codesign', '--verify', '--strict', join(runtime, name))
  }
  for (const name of [...notices, 'icon.icns', 'release-notes.md']) {
    const stat = lstatSync(join(resources, name))
    if (!stat.isFile() || !stat.size) throw Error('Missing resource ' + name)
  }
  if (!readFileSync(join(resources, 'release-notes.md')).equals(readFileSync(notes)))
    throw Error('Bundled release notes differ from the source')
}
// The public fingerprint identifies the release certificate. Signing keys stay in Keychain.
const signing = { releaseCertificate: 'B4912281964FA8E4BC85EF2F00C408D9BC6DFF65' }
const ru = {
  NSMicrophoneUsageDescription: 'Для записи вашего голоса на встречах, в заметках и при диктовке.',
  NSAudioCaptureUsageDescription: 'Для отдельной дорожки со звуком компьютера или выбранной программы.',
  NSScreenCaptureUsageDescription:
    'Для системного звука на встречах. Изображение экрана не сохраняется.',
}

if (option === '--verify') {
  if (process.platform !== 'darwin' || process.arch !== 'arm64') throw Error('Verify on Apple Silicon')
  verifyBundle(resolve(input))
  console.log(JSON.stringify({ version, appId, productName }))
  process.exit(0)
}

if (signedBuild && (process.platform !== 'darwin' || process.arch !== 'arm64'))
  throw Error('Build on Apple Silicon')
checkSpeech(speech)
for (const name of Object.keys(packagedNotices)) {
  const path = join(root, name)
  if (!lstatSync(path).isFile() || !lstatSync(path).size) throw Error('Missing notice ' + name)
}
if (option === '--check-inputs') {
  nativeNotice(root, true)
  console.log(
    JSON.stringify({
      appId,
      version,
      productName,
      icon,
      files: Object.keys(manifest).length,
      target,
      info,
      programs,
      helpers,
      entitlements: { app: audio, capture: audio },
      notices,
    }),
  )
} else {
  if (process.platform !== 'darwin' || process.arch !== 'arm64') throw Error('Build on Apple Silicon')
  const signWith = signingArgs()
  const dev = option === '--dev'
  if (!dev) process.env.MACOSX_DEPLOYMENT_TARGET = '13.0'
  const artifacts = join(root, '.artifacts')
  mkdirSync(artifacts, { recursive: true })
  const output = mkdtempSync(join(artifacts, 'native-mac-' + channel + '-'))
  const bundle = join(output, productName + '.app')
  const contents = join(bundle, 'Contents')
  const resources = join(contents, 'Resources')
  const executables = join(contents, 'MacOS')
  // Share only compiled dependencies between local Test builds. Always assemble and sign a fresh .app.
  const workflow = ci && process.env.GITHUB_ACTIONS === 'true'
  const destination = workflow || dev || option === '--signed-local' || option === '--reuse-local-target'
    ? join(root, 'rust/target')
    : join(output, 'target')
  const { dir, paths } = stageMetal(false)
  run(process.execPath, test ? 'rust/tools/blueprint.mjs' : 'scripts/icons.mjs')
  // Desktop builds the helpers once with npm run native before the reference tests.
  if (!workflow) {
    for (const script of [
      'scripts/ffmpeg.mjs',
      'native/capture/build.mjs',
      'native/keys/build.mjs',
      'native/window/build.mjs',
    ])
      run(process.execPath, script)
  }
  const features = ['resona/dock-filter', ...shaderFeatures().map((name) => 'gpui_platform/' + name)]
  if (test) features.push('resona/test-channel', 'resona-cli/test-channel')
  else features.push('resona/installed', 'resona-cli/installed')
  run(
    'cargo',
    'build',
    '--locked',
    ...(dev ? [] : ['--release', '--target', target]),
    '--manifest-path',
    'rust/Cargo.toml',
    '--target-dir',
    destination,
    '--config',
    paths,
    '-p',
    'resona',
    '-p',
    'resona-cli',
    '-p',
    'resona-tinyasr',
    '--features',
    features.join(','),
  )
  const execs = []
  for (const name of programs) {
    const path = join(executables, name)
    const binaries = dev ? join(destination, 'debug') : join(destination, target, 'release')
    copy(join(binaries, name === productName ? 'resona' : name), path)
    execs.push(path)
  }
  for (const name of helpers) {
    const path = join(resources, 'bin', name)
    copy(join(root, 'native/bin', name), path)
    execs.push(path)
  }
  for (const file of Object.keys(manifest)) {
    const dest = join(resources, 'speech', file)
    copy(join(speech, file), dest)
  }
  copy(notes, join(resources, 'release-notes.md'))
  writeNotices(root, resources, target)
  copy(join(root, dir, 'gpui/LICENSE-APACHE'), join(resources, 'GPUI-LICENSE-APACHE'))
  copy(join(root, dir, 'apple/LICENSE-APACHE'), join(resources, 'GPUI-Apple-LICENSE-APACHE'))
  const iconset = join(output, 'icon.iconset')
  mkdirSync(iconset)
  for (const size of [16, 32, 128, 256, 512])
    for (const scale of [1, 2]) {
      const name = 'icon_' + size + 'x' + size + (scale === 2 ? '@2x' : '') + '.png'
      run(
        'sips',
        '-z',
        String(size * scale),
        String(size * scale),
        test && size * scale <= 64 ? icon + '-' + size * scale + '.png' : icon + '.png',
        '--out',
        join(iconset, name),
      )
    }
  run('iconutil', '-c', 'icns', iconset, '-o', join(resources, 'icon.icns'))
  const plist = join(contents, 'Info.plist')
  writeFileSync(plist, JSON.stringify(info))
  run('plutil', '-convert', 'xml1', plist)
  run('plutil', '-lint', plist)
  for (const language of info.CFBundleLocalizations) {
    const dir = join(resources, language + '.lproj')
    mkdirSync(dir)
    const strings = join(dir, 'InfoPlist.strings')
    writeFileSync(
      strings,
      Object.keys(ru)
        .map(
          (key) =>
            JSON.stringify(key) + ' = ' + JSON.stringify((language === 'ru' ? ru : info)[key]) + ';',
        )
        .join('\n'),
    )
    run('plutil', '-lint', strings)
  }
  const entitlements = join(output, 'audio.plist')
  writeFileSync(entitlements, JSON.stringify(audio))
  run('plutil', '-convert', 'xml1', entitlements)
  for (const path of execs.slice(1))
    sign(path, signWith, basename(path) === 'capture' ? entitlements : undefined)
  sign(bundle, signWith, entitlements)
  verifyBundle(bundle)
  if (ci && process.env.GITHUB_OUTPUT) {
    if (/[\r\n]/.test(bundle)) throw Error('Invalid output path')
    appendFileSync(
      process.env.GITHUB_OUTPUT,
      'bundle=' +
        bundle +
        '\napp=' +
        bundle +
        '\nversion=' +
        version +
        '\nproduct=' +
        productName +
        '\n',
    )
  }
  console.log(signedBuild ? 'Verified signed bundle:' : dev ? 'Local debug bundle:' : 'Local ad hoc bundle:', bundle)
}
