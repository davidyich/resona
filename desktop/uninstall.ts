import { existsSync, lstatSync, realpathSync } from 'node:fs'
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path'

const inside = (parent: string, child: string) => {
  const path = relative(parent, child)
  return path === '' || (path !== '..' && !path.startsWith('..' + sep) && !isAbsolute(path))
}

/** Only the model cache is disposable; never follow a replacement symlink. */
export function modelCleanupTarget(userData: string, models: string) {
  const expected = join(resolve(userData), 'models')
  const info = lstatSync(expected, { throwIfNoEntry: false })
  if (resolve(models) !== expected || (info && (!info.isDirectory() || info.isSymbolicLink())))
    throw Error('Invalid model directory')
  return expected
}

/** The application must be the installed bundle, with all library data outside it. */
export function applicationCleanupTarget(
  executable: string,
  userData: string,
  packaged: boolean,
  library = join(userData, 'vault'),
) {
  const bundle = dirname(dirname(dirname(resolve(executable))))
  if (
    !packaged ||
    bundle !== '/Applications/Resona.app' ||
    realpathSync(executable) !== '/Applications/Resona.app/Contents/MacOS/Resona' ||
    lstatSync(bundle).isSymbolicLink()
  )
    throw Error('Resona must be installed in /Applications')
  for (const path of [userData, library]) {
    if (inside(bundle, resolve(path)) || (existsSync(path) && inside(bundle, realpathSync(path))))
      throw Error('The library must be outside the application bundle')
  }
  return bundle
}
