import { createHash } from 'node:crypto'
import { gunzipSync, zstdDecompressSync } from 'node:zlib'
import { execFileSync } from 'node:child_process'
import { writeFileSync, mkdirSync, readFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'

const files = {
  'darwin-arm64': '0c6dd6d1d0197048be12263ad34afc7f99464ea18679abca7aa111a94107b3c4',
  'win32-x64': '3b54a9c2107cc1e4044c48ff3ea534b59e44869650a9326835c36fde5e8444cd',
  source: '464beb5e7bf0c311e68b45ae2f04e9cc2af88851abb4082231742a74d97b524c',
}
const host = process.platform + '-' + process.arch
const target = process.argv[2] || host
if (!Object.hasOwn(files, target)) throw Error('Unsupported FFmpeg platform')
const name = target === 'source' ? 'ffmpeg-8.1.2.tar.xz' : 'ffmpeg-' + target + '.gz'
const hash = (data) => createHash('sha256').update(data).digest('hex')
async function download(name, url, expected) {
  const cache = join('.artifacts', 'downloads', name)
  let data = existsSync(cache) ? readFileSync(cache) : null
  if (!data || hash(data) !== expected) {
    const response = await fetch(url, { signal: AbortSignal.timeout(180000) })
    if (!response.ok) throw Error(name + ' download returned HTTP ' + response.status)
    data = Buffer.from(await response.arrayBuffer())
    if (hash(data) !== expected) throw Error(name + ' checksum mismatch')
    mkdirSync('.artifacts/downloads', { recursive: true })
    writeFileSync(cache, data)
  }
  return data
}
const data = await download(
  name,
  'https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/' + name,
  files[target],
)
const dir = target === 'source' ? 'release' : target === host ? 'native/bin' : 'native/bin/win'
mkdirSync(dir, { recursive: true })
if (target === 'source') writeFileSync(join(dir, name), data)
else
  writeFileSync(join(dir, target === 'win32-x64' ? 'ffmpeg.exe' : 'ffmpeg'), gunzipSync(data), {
    mode: 0o755,
  })
if (target === 'win32-x64') {
  // This FFmpeg build imports zlib1.dll. Bundle it alongside the executable;
  // a development shell may otherwise hide the missing dependency through PATH.
  const archive = 'mingw-w64-x86_64-zlib-1.4-3-any.pkg.tar.zst'
  const data = await download(
    archive,
    'https://mirror.msys2.org/mingw/mingw64/' + archive,
    '5b9d8501886814d21a621635c28855737218c21dac97701a71b66e4ae8cd5e7e',
  )
  const dll = execFileSync('tar', ['-xOf', '-', 'mingw64/bin/zlib1.dll'], {
    input: zstdDecompressSync(data),
    maxBuffer: 4 * 1024 * 1024,
  })
  writeFileSync(join(dir, 'zlib1.dll'), dll)
}
