// Bundle the Windows runtime and x64 production dependencies staged on a Mac.
import {
  readFileSync,
  writeFileSync,
  mkdirSync,
  cpSync,
  copyFileSync,
  mkdtempSync,
  rmSync,
  renameSync,
} from 'node:fs'
import { join, resolve } from 'node:path'
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import * as PE from 'resedit'

const readJson = (path) => JSON.parse(readFileSync(path, 'utf8'))
import buildChannel from './build-channel.cjs'
const { name, productName, icon, version } = buildChannel()
const { type, description, main, dependencies, devDependencies } = readJson('package.json')
const win = resolve('.artifacts/win')
const hash = readJson('node_modules/electron/checksums.json')[
  'electron-v' + devDependencies.electron + '-win32-x64.zip'
]
if (
  !hash ||
  hash !==
    createHash('sha256')
      .update(readFileSync(join(win, 'electron.zip')))
      .digest('hex')
)
  throw Error('Windows runtime checksum mismatch')
const stage = mkdtempSync(join(win, 'build-'))
try {
  const app = join(stage, productName)
  execFileSync('unzip', ['-q', join(win, 'electron.zip'), '-d', app])
  const original = join(app, 'electron.exe')
  const exe = PE.NtExecutable.from(readFileSync(original), { ignoreCert: true })
  const resources = PE.NtExecutableResource.from(exe)
  const ico = PE.Data.IconFile.from(readFileSync(icon + '.ico'))
  for (const { id, lang } of PE.Resource.IconGroupEntry.fromEntries(resources.entries)) {
    PE.Resource.IconGroupEntry.replaceIconsForResource(
      resources.entries,
      id,
      lang,
      ico.icons.map((i) => i.data),
    )
  }
  // PE version fields are four integers. Retain the prerelease name in
  // Explorer's product version while keeping the numeric patch intact.
  const numericVersion = version.replace(/-beta\.(\d+)$/, '.$1')
  for (const v of PE.Resource.VersionInfo.fromEntries(resources.entries)) {
    v.setProductVersion(numericVersion)
    v.setFileVersion(numericVersion)
    for (const language of v.getAllLanguagesForStringValues()) {
      v.setStringValues(language, {
        ProductName: productName,
        ...(version !== numericVersion ? { ProductVersion: version } : {}),
        InternalName: productName,
        FileDescription: productName,
        OriginalFilename: productName + '.exe',
        CompanyName: productName,
        LegalCopyright: productName,
      })
    }
    v.outputToResourceEntries(resources.entries)
  }
  resources.outputResource(exe)
  writeFileSync(join(app, productName + '.exe'), Buffer.from(exe.generate()))
  rmSync(original)
  rmSync(join(app, 'resources/default_app.asar'), { force: true })
  const base = join(app, 'resources/app')
  mkdirSync(base, { recursive: true })
  writeFileSync(
    join(base, 'package.json'),
    JSON.stringify({ name, version, productName, type, description, main, dependencies }),
  )
  cpSync('dist', join(base, 'dist'), { recursive: true })
  for (const [mod, number] of Object.entries(dependencies)) {
    if (readJson(join(win, 'node_modules', mod, 'package.json')).version !== number)
      throw Error(mod + ' dependency mismatch')
  }
  for (const mod of ['@koromix/koffi-win32-x64', '@transcribe-cpp/win32-x64-cpu-vulkan']) {
    readJson(join(win, 'node_modules', mod, 'package.json'))
  }
  cpSync(join(win, 'node_modules'), join(base, 'node_modules'), { recursive: true })
  mkdirSync(join(app, 'resources/bin'))
  for (const file of [
    'capture.exe',
    'keys.exe',
    'ffmpeg.exe',
    'zlib1.dll',
    'resona_audio.dll',
    'resona_window.dll',
  ])
    copyFileSync(join('native/bin/win', file), join(app, 'resources/bin', file))
  mkdirSync('release', { recursive: true })
  const archive = join(stage, 'windows.zip')
  execFileSync('zip', ['-q', '-r', archive, productName], { cwd: stage })
  execFileSync('unzip', ['-tq', archive])
  const path = resolve('release', productName + '-' + version + '-win-x64.zip')
  renameSync(archive, path)
  console.log(path)
} finally {
  rmSync(stage, { recursive: true, force: true })
}
