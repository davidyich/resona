import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { defaults, type Preferences, type Settings } from '../desktop/domain'
import {
  mergeProviderPreferences,
  normalizeProviderPreferences,
  publicSettings,
  validProviderPreferences,
} from '../desktop/provider-settings'
import { Vault } from '../desktop/vault'
import { chat } from '../desktop/analysis'
import { ask } from '../desktop/assistant'
import { LibraryIndex } from '../desktop/retrieval'

const keychain = {
  isAsyncEncryptionAvailable: async () => true,
  encryptStringAsync: async (value: string) => Buffer.from(value),
  decryptStringAsync: async (value: Buffer) => ({ result: value.toString(), shouldReEncrypt: false }),
}
const settings = (): Settings => ({
  ...defaults,
  keys: {
    openai: 'example-openai-key',
    polza: 'example-polza-key',
    openrouter: 'example-openrouter-key',
    deepseek: 'example-deepseek-key',
    token: 'example-token',
    passphrase: 'example-passphrase',
  },
})

test('Legacy chat model migrates to its provider without replacing analysis models', () => {
  const { assistantModels: _, ...legacy } = defaults
  const migrated = normalizeProviderPreferences({
    ...legacy,
    assistantProvider: 'openrouter',
    assistantModel: 'custom/chat',
    models: { ...defaults.models, openai: 'custom-analysis' },
  })
  assert.equal(migrated.assistantModel, 'custom/chat')
  assert.equal(migrated.assistantModels.openrouter, 'custom/chat')
  assert.equal(migrated.assistantModels.openai, defaults.assistantModels.openai)
  assert.equal(migrated.models.openai, 'custom-analysis')
})

test('Provider switches restore separate chat and analysis models, including partial updates', () => {
  let prefs: Preferences = mergeProviderPreferences(defaults, { assistantModel: 'openai-chat-custom' })
  prefs = mergeProviderPreferences(prefs, {
    assistantProvider: 'deepseek',
    assistantModel: 'deepseek-chat-custom',
  })
  prefs = mergeProviderPreferences(prefs, { assistantProvider: 'openai' })
  assert.equal(prefs.assistantModel, 'openai-chat-custom')
  prefs = mergeProviderPreferences(prefs, {
    provider: 'polza',
    models: { polza: 'custom-analysis' } as Preferences['models'],
  })
  assert.equal(prefs.assistantModel, 'openai-chat-custom')
  assert.equal(prefs.models.polza, 'custom-analysis')
  assert.equal(prefs.models.openai, defaults.models.openai)
  prefs = mergeProviderPreferences(prefs, { assistantProvider: 'deepseek' })
  assert.equal(prefs.assistantModel, 'deepseek-chat-custom')
  assert.equal(prefs.models.deepseek, defaults.models.deepseek)
  assert.equal(defaults.assistantModels.openai, defaults.assistantModel, 'Defaults must not mutate')
  assert.equal(validProviderPreferences(prefs), true)
  const cleared = mergeProviderPreferences(prefs, { assistantModel: '', assistantEnabled: false })
  assert.equal(cleared.assistantModels.deepseek, '')
  assert.equal(validProviderPreferences(cleared), true)
  assert.equal(validProviderPreferences({ ...cleared, assistantEnabled: true }), false)
})

test('All provider keys and models survive encrypted vault reopen; snapshots expose flags only', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'resona-providers-'))
  t.after(() => rmSync(root, { force: true, recursive: true }))
  const vault = await Vault.open(root, keychain)
  let prefs = mergeProviderPreferences(vault.prefs, {
    assistantProvider: 'openrouter',
    assistantModel: 'router-chat',
  })
  prefs = mergeProviderPreferences(prefs, {
    assistantProvider: 'openai',
    assistantModel: 'openai-chat',
    provider: 'polza',
    models: { ...prefs.models, polza: 'polza-analysis' },
  })
  vault.settings({ ...prefs, keys: settings().keys })
  await vault.setEncryption(true)
  const reopened = await Vault.open(root, keychain)
  assert.deepEqual(reopened.prefs.keys, settings().keys)
  assert.equal(reopened.prefs.assistantModels.openrouter, 'router-chat')
  assert.equal(reopened.prefs.assistantModels.openai, 'openai-chat')
  assert.equal(reopened.prefs.models.polza, 'polza-analysis')
  const snapshot = publicSettings(reopened.prefs)
  for (const value of Object.values(settings().keys)) {
    assert.equal(JSON.stringify(snapshot).includes(value), false)
    assert.equal(readFileSync(join(root, 'settings.box')).includes(value), false)
  }
  assert.deepEqual(Object.values(snapshot.keys), [true, true, true, true, true, true])
  assert.equal(Object.hasOwn(snapshot.prefs, 'keys'), false)
})

test('Legacy encrypted settings reopen with the selected chat model preserved', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'resona-legacy-providers-'))
  t.after(() => rmSync(root, { force: true, recursive: true }))
  const vault = await Vault.open(root, keychain)
  const { assistantModels: _, ...legacy } = settings()
  vault.settings({
    ...legacy,
    assistantProvider: 'polza',
    assistantModel: 'old-polza-chat',
  } as Settings)
  const reopened = await Vault.open(root, keychain)
  assert.equal(reopened.prefs.assistantModel, 'old-polza-chat')
  assert.equal(reopened.prefs.assistantModels.polza, 'old-polza-chat')
  assert.deepEqual(reopened.prefs.keys, legacy.keys)
})

test('Analysis and chat requests use their own provider, key and model', async (t) => {
  const requests: { url: string; key: string; model: string }[] = []
  t.mock.method(globalThis, 'fetch', async (url: unknown, init?: RequestInit) => {
    const body = JSON.parse(String(init?.body))
    requests.push({
      url: String(url),
      key: new Headers(init?.headers).get('authorization')!,
      model: body.model,
    })
    return Response.json({ choices: [{ message: { content: '{"answer":"ok","proposal":null}' } }] })
  })
  const prefs: Settings = {
    ...settings(),
    assistantEnabled: true,
    assistantProvider: 'openrouter',
    assistantModel: 'custom-router-chat',
    provider: 'polza',
    models: { ...defaults.models, polza: 'custom-polza-analysis' },
  }
  await chat(prefs, 'test', 'test')
  await ask(new LibraryIndex(), [], prefs, 'hello', [])
  assert.deepEqual(requests, [
    {
      url: 'https://polza.ai/api/v1/chat/completions',
      key: 'Bearer example-polza-key',
      model: 'custom-polza-analysis',
    },
    {
      url: 'https://openrouter.ai/api/v1/chat/completions',
      key: 'Bearer example-openrouter-key',
      model: 'custom-router-chat',
    },
  ])
})
