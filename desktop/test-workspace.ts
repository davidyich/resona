import { existsSync, lstatSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { libraryLocation, readMarker } from './library-location'
import { t } from './i18n'
import type { Settings } from './domain'

export type OriginalLibrary = { root: string; id: string; models: string }

export function originalLibrary(profile: string): OriginalLibrary {
  try {
    const root = libraryLocation(profile)
    const id = readMarker(root)
    if (!existsSync(join(root, 'settings.json')) && !existsSync(join(root, 'settings.box')))
      throw Error()
    return { root, id, models: join(profile, 'models') }
  } catch {
    throw Error(
      t(
        'Библиотека Resona недоступна. Откройте обычную Resona на этом компьютере и проверьте папку библиотеки.',
        'The Resona library is unavailable. Open the regular Resona app on this computer and check the library folder.',
      ),
    )
  }
}

const selection = (profile: string) => join(profile, 'preview-library')
export const previewSelected = (profile: string) => existsSync(selection(profile))
export function selectedLibrary(profile: string, originalProfile: string) {
  const path = selection(profile)
  if (!lstatSync(path, { throwIfNoEntry: false })?.isFile()) return
  const source = originalLibrary(originalProfile)
  if (readFileSync(path, 'utf8') !== source.id)
    throw Error(
      t(
        'Библиотека Resona сменилась. Выберите её заново.',
        'The Resona library has changed. Select it again.',
      ),
    )
  return source
}

export function selectLibrary(profile: string, originalProfile: string, preview: boolean) {
  const path = selection(profile)
  if (!preview) return rmSync(path, { force: true })
  if (selectedLibrary(profile, originalProfile)) return
  const { id } = originalLibrary(originalProfile)
  writeFileSync(path, id, { flag: 'wx', mode: 0o600, flush: true })
}

// Only settings the user can change locally enter the test workspace.
// Provider credentials remain available in the main process; GitHub credentials
// and scheduled activity stay with the original instance.
export function previewSettings(original: Settings): Settings {
  return {
    ...original,
    keys: { ...original.keys, token: '', passphrase: '' },
    autoSync: false,
    repo: '',
    audio: false,
    cliEnabled: false,
    markdownObjects: false,
    onboarded: true,
    modelsReviewed: true,
    recipes: original.recipes.map((recipe) => ({ ...recipe, repeat: 'manual', since: 0 })),
    recipeRuns: {},
    schedules: {
      daily: { ...original.schedules.daily, enabled: false, since: 0 },
      weekly: { ...original.schedules.weekly, enabled: false, since: 0 },
    },
  }
}
