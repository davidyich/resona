// Build the notice inventory from the locked, target-specific dependency graph.
// No checkout path or user directory goes into the generated notice.
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { lstatSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, resolve, sep } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const registry = 'registry+https://github.com/rust-lang/crates.io-index'
const targets = ['x86_64-pc-windows-msvc', 'aarch64-apple-darwin']
const notice = /^(?:licen[cs]es?|notice|copyright|unlicense|copying)(?:[._-]|$)/i

// Keep the same names at the root of the Windows archive and in Resources
// on macOS, so that the links in the native notice work in both packages.
export const packagedNotices = {
  LICENSE: 'LICENSE',
  'rust/desktop/fonts/OFL.txt': 'Onest-OFL.txt',
  'rust/desktop/art/Lucide-LICENSE': 'Lucide-LICENSE',
  'assets/licenses/FFmpeg-COPYING.LGPLv2.1': 'FFmpeg-COPYING.LGPLv2.1',
  'assets/licenses/FFmpeg-LICENSE.md': 'FFmpeg-LICENSE.md',
  'assets/licenses/rust-stdlib/Apache-2.0.txt': 'Rust-stdlib-Apache-2.0.txt',
  'assets/licenses/rust-stdlib/MIT.txt': 'Rust-stdlib-MIT.txt',
  'assets/licenses/rust-stdlib/COPYRIGHT-library.html': 'Rust-stdlib-COPYRIGHT-library.html',
  'assets/licenses/ggml-LICENSE.txt': 'ggml-LICENSE.txt',
  'assets/licenses/miniz-LICENSE.txt': 'miniz-LICENSE.txt',
  'assets/licenses/transcribe.cpp-MIT.txt': 'transcribe.cpp-MIT.txt',
  'assets/licenses/zlib-LICENSE.txt': 'zlib-LICENSE.txt',
  'assets/silero/NOTICE': 'Silero-NOTICE',
  'assets/silero/LICENSE': 'Silero-LICENSE',
  'assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf/LICENSE': 'Sortformer-LICENSE',
  'assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf/NOTICE': 'Sortformer-NOTICE',
}
export const noticeNames = [...Object.values(packagedNotices), 'RUST-NOTICES.txt', 'THIRD_PARTY_NOTICES.md']

export function nativeNotice(root, packaged = false) {
  const file = readFileSync(join(root, 'THIRD_PARTY_NOTICES.md'), 'utf8').replaceAll('\r\n', '\n')
  const heading = '# Resona · Rust / GPUI'
  let text = file
  if (!file.startsWith(heading + '\n')) {
    const section = pattern => {
      const body = file.match(pattern)?.[1]
      if (!body) throw Error('Review the updated third-party notice before packaging')
      return body.trim()
    }
    const ffmpeg = section(/(## FFmpeg\n[\s\S]+?)\n## /)
      .replace(' прилагается к релизу Resona отдельным файлом', ' доступен по ссылкам ниже')
    const speech = section(/(## Модели речи\n[\s\S]+?)\n## /)
      .replace('[каталоге моделей](speech/models.ts)', 'каталоге моделей')
      .replace('[лицензия и атрибуция](assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf)',
        '[лицензия](assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf/LICENSE), [атрибуция](assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf/NOTICE)')
    text = [
      heading,
      '## Приложение',
      'Зависимости Rust, их версии, источники, авторы и тексты лицензий перечислены в [RUST-NOTICES.txt](RUST-NOTICES.txt). GPUI 0.3.0 включает изменения Resona в отрисовке и компоновке интерфейса.',
      'Стандартная библиотека Rust · [Apache 2.0](assets/licenses/rust-stdlib/Apache-2.0.txt), [MIT](assets/licenses/rust-stdlib/MIT.txt), [авторство](assets/licenses/rust-stdlib/COPYRIGHT-library.html).',
      'Шрифт [Onest](rust/desktop/fonts/OFL.txt) распространяется по SIL OFL 1.1. Значки [Lucide и Feather](rust/desktop/art/Lucide-LICENSE) распространяются по ISC и MIT.',
      '## Распознавание',
      '[transcribe.cpp 0.6.0](https://github.com/handy-computer/transcribe.cpp/releases/tag/v0.6.0) · [MIT](assets/licenses/transcribe.cpp-MIT.txt), [ggml](assets/licenses/ggml-LICENSE.txt), [miniz](assets/licenses/miniz-LICENSE.txt).',
      ffmpeg, speech,
    ].join('\n\n') + '\n'
  }
  if (packaged) for (const [source, target] of Object.entries(packagedNotices))
    text = text.replaceAll('](' + source + ')', '](' + target + ')')
  for (const [, path] of text.matchAll(/\]\((?!https:\/\/)([^)]+)\)/g)) {
    if (path === 'RUST-NOTICES.txt') continue
    if (packaged ? !noticeNames.includes(path) : !Object.hasOwn(packagedNotices,path))
      throw Error('Unknown link in notice: ' + path)
  }
  return text
}

export function writeNotices(root, destination, target) {
  const notices = cargoNotices(root, [target])
  const emit = (file, data) => {
    if (!data.length) throw Error('Empty notice: ' + file)
    const output = join(destination, file)
    try {
      const stat = lstatSync(output)
      if (!stat.isFile() || stat.nlink !== 1) throw Error('Unexpected link at ' + file)
    } catch (e) { if (e.code !== 'ENOENT') throw e }
    writeFileSync(output, data)
  }
  for (const [name, file] of Object.entries(packagedNotices)) {
    const source = join(root, name)
    if (!lstatSync(source).isFile()) throw Error('Expected notice: ' + name)
    emit(file, readFileSync(source))
  }
  emit('THIRD_PARTY_NOTICES.md', nativeNotice(root, true))
  emit('RUST-NOTICES.txt', notices.text)
}

function readNotices(dir, files = [], sub = '') {
  for (const entry of readdirSync(join(dir, sub), { withFileTypes: true })) {
    if (!sub && !notice.test(entry.name)) continue
    const name = sub + entry.name
    if (entry.isFile() && !/\.(?:rs|js|png|pdf|svg)$/i.test(name)) files.push(name)
    else if (!sub && entry.isDirectory()) readNotices(dir, files, name + '/')
    else if (entry.isSymbolicLink()) throw Error('Link in crate notices')
  }
  return files.sort()
}

export function cargoNotices(root, platforms = targets) {
  const sources = new Map()
  const texts = new Map()
  const fallback = new Set()
  const hash = bytes => createHash('sha256').update(bytes).digest('hex')
  const lock = new Map([...readFileSync(join(root, 'rust/Cargo.lock'), 'utf8')
    .matchAll(/^\[\[package\]\]\r?\nname = "([^"]+)"\r?\nversion = "([^"]+)"\r?\nsource = "registry\+[^"]+"\r?\nchecksum = "([a-f0-9]{64})"/gm)]
    .map(([,name,version,digest]) => [name + ' ' + version, digest]))

  for (const target of platforms) {
    if (!targets.includes(target)) throw Error('Unexpected license target')
    const metadata = JSON.parse(execFileSync('cargo', [
      'metadata', '--locked', '--offline', '--format-version', '1', '--filter-platform', target,
      '--manifest-path', 'rust/Cargo.toml', '--features', 'resona/test-channel,resona/dock-filter',
    ], { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 }))
    const graph = new Map(metadata.resolve.nodes.map(node => [node.id, node.deps]))
    const pkgs = new Map(metadata.packages.map(p => [p.id, p]))
    // Both clients use the same CLI crate. Include normal transitive edges,
    // leaving test/build-only tools outside of the packaged runtime inventory.
    const active = new Set(metadata.packages.filter(p => ['resona','resona-cli','resona-tinyasr'].includes(p.name)).map(p => p.id))
    for (const id of active) {
      for (const dep of graph.get(id)) if (dep.dep_kinds.some(k => k.kind === null)) active.add(dep.pkg)
    }
    for (const id of active) {
      const pkg = pkgs.get(id)
      if (!pkg.source && pkg.name.startsWith('resona')) continue
      const key = pkg.name + ' ' + pkg.version
      if (pkg.source !== registry || !lock.has(key) || !pkg.license)
        throw Error('Unreviewed source or missing license for ' + key)
      if (sources.has(key)) {
        sources.get(key).targets.push(target)
        continue
      }
      const dir = dirname(pkg.manifest_path)
      const documents = []
      const add = (name, data) => {
        const digest = hash(data)
        texts.set(digest, data)
        documents.push(name + ' · ' + digest)
      }
      for (const name of readNotices(dir)) {
        const file = join(dir, name)
        if (!lstatSync(file).isFile() || relative(dir, file).startsWith('..' + sep))
          throw Error('Invalid license path in ' + key)
        const data = readFileSync(file, 'utf8').replaceAll('\r\n','\n').trim()
        if (data) add(name, data)
      }
      if (!documents.length) {
        // Some archives contain only SPDX metadata. Keep that distinction
        // visible in the report, never fabricate a copyright holder or year.
        const license = pkg.license.includes('Apache-2.0') ? 'Apache-2.0' : pkg.license
        if (!['MIT','Apache-2.0','MPL-2.0'].includes(license)) throw Error('Missing license text for ' + key)
        const standard = license === 'MPL-2.0'
          ? join(root, 'rust/tools/MPL-2.0.txt')
          : join(root, 'assets/licenses/rust-stdlib', license + '.txt')
        const generic = readFileSync(standard, 'utf8')
          .replaceAll('\r\n','\n').replace('Copyright (c) <year> <copyright holders>\n','').trim()
        if (license === 'MPL-2.0' && hash(generic) !== 'c76f740d1521b9bed9ca7a04ad526c310493c62621b1341d623b431736533b30')
          throw Error('Unexpected text for ' + license)
        add('SPDX ' + license + ' (standard terms)', generic)
        fallback.add(key)
      }
      sources.set(key, {
        targets: [target], license: pkg.license,
        authors: pkg.authors.map(author => author.replace(/\s*<[^>]+>$/, '')).join(', '),
        documents,
      })
    }
  }
  const lines = ['Rust dependencies · Resona', '', 'Sources and notice text hashes (SHA-256)', '']
  for (const key of [...sources.keys()].sort()) {
    const pkg = sources.get(key)
    const [name, version] = key.split(' ')
    lines.push(key + ' · ' + pkg.license, 'https://crates.io/crates/' + name + '/' + version,
      'Archive SHA-256 ' + lock.get(key), pkg.targets.join(', '))
    if (pkg.authors) lines.push('Authors from Cargo.toml · ' + pkg.authors)
    lines.push(...pkg.documents, '')
  }
  for (const digest of [...texts.keys()].sort()) lines.push('===== ' + digest + ' =====', '', texts.get(digest), '')
  return { packages: sources.size, documents: texts.size, standardTerms: [...fallback].sort(), text: lines.join('\n') }
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  const root = fileURLToPath(new URL('../../', import.meta.url))
  const [option,channel,...extra] = process.argv.slice(2)
  if (option === '--windows-names' && !channel) {
    console.log(noticeNames.join('\n'))
  } else if (option === '--stage-windows' && ['Test','Stable'].includes(channel) && !extra.length) {
    let dest = root
    for (const name of ['.artifacts','native',channel]) {
      dest = join(dest,name)
      if (!lstatSync(dest).isDirectory()) throw Error('Expected local stage')
    }
    writeNotices(root, dest, targets[0])
  } else throw Error('Expected --windows-names or --stage-windows Test|Stable')
}
