import { defaults, type Preferences, type Provider, type Settings, type Secrets } from './domain'

export const endpoints: Record<Provider, string> = {
  openai: 'https://api.openai.com/v1',
  polza: 'https://polza.ai/api/v1',
  openrouter: 'https://openrouter.ai/api/v1',
  deepseek: 'https://api.deepseek.com',
}
const providerIds = Object.keys(endpoints) as Provider[]
const isProvider = (value: unknown): value is Provider => providerIds.includes(value as Provider)
const modelMap = (base: Record<Provider, string>, saved?: Partial<Record<Provider, string>>) =>
  Object.fromEntries(providerIds.map((id) => [id, saved?.[id] ?? base[id]])) as Record<Provider, string>

/** Restore older settings without losing the previously selected chat model. */
export function normalizeProviderPreferences(prefs: Partial<Preferences>) {
  const provider = isProvider(prefs.provider) ? prefs.provider : defaults.provider
  const assistantProvider = isProvider(prefs.assistantProvider)
    ? prefs.assistantProvider
    : defaults.assistantProvider
  const models = modelMap(defaults.models, prefs.models)
  const assistantModels = modelMap(defaults.assistantModels, prefs.assistantModels)
  const assistantModel = prefs.assistantModel ?? assistantModels[assistantProvider]
  assistantModels[assistantProvider] = assistantModel
  return { provider, models, assistantProvider, assistantModel, assistantModels }
}

/** Merge only changed providers and keep the active scalar for older callers. */
export function mergeProviderPreferences(
  current: Preferences,
  patch: Partial<Preferences>,
): Preferences {
  const base = normalizeProviderPreferences(current)
  const assistantModels = modelMap(base.assistantModels, patch.assistantModels)
  const assistantProvider = patch.assistantProvider ?? base.assistantProvider
  const assistantModel = patch.assistantModel ?? assistantModels[assistantProvider]
  assistantModels[assistantProvider] = assistantModel
  return {
    ...current,
    ...patch,
    models: modelMap(base.models, patch.models),
    assistantProvider,
    assistantModel,
    assistantModels,
  }
}

export function validProviderPreferences(prefs: Preferences) {
  const validModels = (models: Record<Provider, string>) =>
    models && providerIds.every((id) => typeof models[id] === 'string' && models[id].length <= 200)
  return (
    isProvider(prefs.provider) &&
    isProvider(prefs.assistantProvider) &&
    typeof prefs.dictationCleanup === 'boolean' &&
    isProvider(prefs.cleanupProvider) &&
    typeof prefs.cleanupModel === 'string' &&
    prefs.cleanupModel.length <= 200 &&
    validModels(prefs.models) &&
    validModels(prefs.assistantModels) &&
    typeof prefs.assistantModel === 'string' &&
    prefs.assistantModel.length <= 200 &&
    prefs.assistantModels[prefs.assistantProvider] === prefs.assistantModel &&
    (!prefs.autoIndex || !!prefs.models[prefs.provider].trim()) &&
    (!prefs.assistantEnabled || !!prefs.assistantModel.trim())
  )
}

/** Snapshots expose saved-key presence, never the saved credentials. */
export function publicSettings(settings: Settings) {
  const { keys: secrets, ...prefs } = settings
  const names: (keyof Secrets)[] = [...providerIds, 'token', 'passphrase']
  const keys = Object.fromEntries(names.map((id) => [id, !!secrets[id]])) as Record<
    keyof Secrets,
    boolean
  >
  return { prefs, keys }
}
