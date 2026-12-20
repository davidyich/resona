import { createHash, randomUUID } from 'node:crypto'
import {
  constants,
  createReadStream,
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  realpathSync,
  renameSync,
  rmdirSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs'
import { copyFile } from 'node:fs/promises'
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path'
import { t } from './i18n'
import { uuid } from './library-storage'

// Kept separately from installation.json, which the uninstaller removes.
// Pairing it with an ID in the library avoids creating an empty replacement
// when a removable disk is unavailable or mounted at a different location.
const marker = '.resona-library'
const pointer = (profile: string) => join(profile, 'library-location.json')
const unavailable = () =>
  Error(
    t(
      'Папка библиотеки недоступна или была заменена. Подключите диск или верните папку на место и перезапустите Resona.',
      'The library folder is unavailable or was replaced. Reconnect the drive or restore the folder and restart Resona.',
    ),
  )
const conflict = () =>
  Error(
    t(
      'Выберите пустую папку вне приложения и текущей библиотеки.',
      'Choose an empty folder outside the app and the current library.',
    ),
  )
const info = (file: string) => lstatSync(file, { throwIfNoEntry: false })
const inside = (parent: string, file: string) => {
  const part = relative(parent, file)
  return !isAbsolute(part) && part !== '..' && !part.startsWith('..' + sep)
}
export function readMarker(root: string) {
  const file = join(root, marker)
  if (!info(root)?.isDirectory() || !info(file)?.isFile()) throw unavailable()
  const id = readFileSync(file, 'utf8')
  if (!uuid.test(id)) throw unavailable()
  return id
}

export function libraryLocation(profile: string, documents?: string) {
  const file = pointer(profile)
  if (info(file)) {
    if (!info(file)?.isFile()) throw unavailable()
    const { path, id } = JSON.parse(readFileSync(file, 'utf8'))
    if (typeof path !== 'string' || !isAbsolute(path) || readMarker(path) !== id) throw unavailable()
    return path
  }
  // Existing installs stay where they are. In particular, do not move a
  // plain library into potentially cloud-synced Documents without consent.
  const legacy = join(profile, 'vault')
  if (info(legacy) && !info(legacy)?.isDirectory()) throw unavailable()
  if (!documents || (existsSync(legacy) && readdirSync(legacy).length)) return legacy
  // Never claim an unrelated Documents/Resona folder.
  for (let n = 1; n <= 100; n++) {
    const folder = join(documents, n === 1 ? 'Resona' : 'Resona (' + n + ')')
    const stat = info(folder)
    if (!stat || (stat.isDirectory() && !readdirSync(folder).length)) return folder
  }
  throw conflict()
}

export function rememberLibrary(profile: string, root: string) {
  if (!info(root)?.isDirectory()) throw unavailable()
  if (!info(join(root, marker)))
    writeFileSync(join(root, marker), randomUUID(), { flag: 'wx', mode: 0o600, flush: true })
  const id = readMarker(root)
  const target = pointer(profile)
  const serialized = JSON.stringify({ path: root, id })
  if (info(target)?.isFile() && readFileSync(target, 'utf8') === serialized) return
  const tmp = target + '.' + randomUUID()
  try {
    writeFileSync(tmp, serialized, { flag: 'wx', mode: 0o600, flush: true })
    renameSync(tmp, target)
  } finally {
    if (info(tmp)) unlinkSync(tmp)
  }
}

export function libraryDestination(selected: string, root: string, profile: string, appDir: string) {
  if (!isAbsolute(selected) || !info(selected)?.isDirectory()) throw conflict()
  const folder = realpathSync(selected)
  const destination = readdirSync(folder).length ? join(folder, 'Resona') : folder
  const source = realpathSync(root)
  if (
    inside(source, destination) ||
    inside(destination, source) ||
    inside(realpathSync(profile), destination) ||
    inside(realpathSync(appDir), destination) ||
    (info(destination) && (!info(destination)?.isDirectory() || readdirSync(destination).length))
  )
    throw conflict()
  return destination
}

function checkedPath(root: string, name: string) {
  const file = resolve(root, name)
  if (isAbsolute(name) || !inside(root, file) || !info(root)?.isDirectory() || !info(file)?.isFile()) throw unavailable()
  for (let dir = dirname(file); dir !== root; dir = dirname(dir))
    if (!info(dir)?.isDirectory() || dirname(dir) === dir) throw unavailable()
  return file
}

async function digest(file: string) {
  const hash = createHash('sha256')
  for await (const chunk of createReadStream(file)) hash.update(chunk)
  return hash.digest('hex')
}

// Never recurse into an arbitrary user directory. The inventory is supplied
// by the open vault and includes only its own records, keys and media.
function cleanDirectories(root: string, files: string[]) {
  const dirs = new Set<string>()
  for (const name of files)
    for (let dir = dirname(resolve(root, name)); dir !== root && inside(root, dir); dir = dirname(dir)) dirs.add(dir)
  for (const dir of [...dirs].sort((a, b) => b.length - a.length)) {
    try {
      rmdirSync(dir)
    } catch {
      /* Leave folders containing other documents. */
    }
  }
}

function inventory(profile: string, root: string, files: string[]) {
  if (libraryLocation(profile) !== root) throw unavailable()
  return [...files, marker].map((name) => {
    const file = checkedPath(root, name)
    const stat = lstatSync(file)
    return { name, file, stat }
  })
}
type Inventory = ReturnType<typeof inventory>
function unchanged(root: string, item: Inventory[number]) {
  const now = lstatSync(checkedPath(root, item.name))
  if (
    now.ino !== item.stat.ino ||
    now.dev !== item.stat.dev ||
    now.size !== item.stat.size ||
    now.mtimeMs !== item.stat.mtimeMs
  )
    throw unavailable()
}

export async function moveLibraryFiles(
  profile: string,
  root: string,
  destination: string,
  appDir: string,
  files: string[],
) {
  if (
    realpathSync(dirname(destination)) !== dirname(destination) ||
    (info(destination) && (!info(destination)?.isDirectory() || readdirSync(destination).length))
  )
    throw conflict()
  const created = !info(destination)
  if (created) mkdirSync(destination, { mode: 0o700 })
  const copied: Inventory = []
  let items: Inventory
  try {
    if (libraryDestination(destination, root, profile, appDir) !== destination) throw conflict()
    items = inventory(profile, root, files)
    for (const item of items) {
      const target = join(destination, item.name)
      mkdirSync(dirname(target), { recursive: true, mode: 0o700 })
      if (realpathSync(dirname(target)) !== dirname(target)) throw conflict()
      unchanged(root, item)
      await copyFile(item.file, target, constants.COPYFILE_EXCL | constants.COPYFILE_FICLONE)
      copied.push({ name: item.name, file: target, stat: lstatSync(target) })
      const [original, copy] = await Promise.all([digest(item.file), digest(target)])
      if (original !== copy) throw unavailable()
    }
    for (const item of items) unchanged(root, item)
    for (const item of copied) unchanged(destination, item)
    if (readMarker(destination) !== readMarker(root)) throw unavailable()
    // Commit only after every file (including the original key) has been checked.
    rememberLibrary(profile, destination)
  } catch (error) {
    for (const item of copied) {
      try {
        unchanged(destination, item)
        unlinkSync(item.file)
      } catch {
        /* Never follow a changed path. */
      }
    }
    cleanDirectories(destination, copied.map((item) => item.name))
    if (created)
      try {
        rmdirSync(destination)
      } catch {
        /* no longer empty */
      }
    throw error
  }
  // The destination is now authoritative, even if an old file is held open.
  let cleaned = true
  for (const item of items) {
    try {
      unchanged(root, item)
      unlinkSync(item.file)
    } catch {
      cleaned = false
    }
  }
  cleanDirectories(root, files)
  return cleaned
}

export function eraseLibraryFiles(profile: string, root: string, files: string[]) {
  const items = inventory(profile, root, files)
  // Stage on the same volume so a locked file can abort the entire operation
  // without losing the key, the settings or any of the recordings.
  const stage = join(root, '.resona-erase-' + randomUUID())
  mkdirSync(stage, { mode: 0o700 })
  const moved: string[] = []
  try {
    for (const item of items) {
      unchanged(root, item)
      renameSync(item.file, join(stage, String(moved.length)))
      moved.push(item.file)
    }
    unlinkSync(pointer(profile))
  } catch (err) {
    for (const [index, path] of moved.entries()) renameSync(join(stage, String(index)), path)
    rmdirSync(stage)
    throw err
  }
  for (const index of moved.keys()) unlinkSync(join(stage, String(index)))
  rmdirSync(stage)
  cleanDirectories(root, files)
}
