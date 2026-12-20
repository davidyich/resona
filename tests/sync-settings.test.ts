import { test } from 'node:test'
import assert from 'node:assert/strict'
import { defaults, type Settings } from '../desktop/domain'
import { settingsAdapter, sanitizeSettings } from '../desktop/sync-settings'
import { refreshSettings, settingsChanges } from '../ui/settings-draft'

test('remote settings cannot inject credentials or device fields, and a local edit during sync survives', () => {
  let prefs: Settings = {
    ...defaults,
    keys: {
      openai: 'only here',
      deepseek: '',
      polza: '',
      openrouter: '',
      passphrase: 'secret',
      token: 'github',
    },
  }
  const settings = settingsAdapter(
    () => prefs,
    (next) => {
      prefs = next
    },
  )
  const expected = settings.read()
  prefs = { ...prefs, analysisPrompt: 'Typed while syncing' }
  const harmful = {
    keys: { openai: 'wrong' },
    passphrase: 'x',
    repo: 'another/repo',
    syncProvider: 'cloudflare',
    syncEndpoint: 'https://untrusted.example',
    micId: 'other',
    cliEnabled: true,
    markdownObjects: true,
    listen: false,
    models: { openai: 'invalid' },
    'models.evil': 'injected',
    'models.openai': { keys: 'should not travel' },
    sectionOrder: ['unknown'],
    quietMinutes: -2,
    dictation: 'invalid',
    topicStyles: [{ key: 'person', icon: 'User', color: 'red', token: 'nested' }],
    schedules: { daily: { enabled: true } },
    'daily.time': '99:00',
    summaryPrompt: '',
    cleanupPrompt: 'a'.repeat(6001),
  }
  assert.deepEqual(sanitizeSettings(harmful), {
    topicStyles: [{ key: 'person', icon: 'User', color: 'red' }],
  })
  settings.apply({ ...expected, ...harmful, analysisPrompt: 'Remote', showTasks: false }, expected)
  assert.equal(prefs.analysisPrompt, 'Typed while syncing')
  assert.equal(prefs.showTasks, false)
  assert.equal(prefs.keys.openai, 'only here')
  assert.equal(prefs.cliEnabled, false)
  assert.equal(prefs.repo, '')
  assert.equal(prefs.syncProvider, 'github')
  assert.equal(prefs.syncEndpoint, '')
})

test('an open settings draft keeps local input and adopts untouched remote fields', () => {
  const edited = {
    ...defaults,
    cleanupPrompt: 'local',
    models: { ...defaults.models, openai: 'chosen-here' },
  }
  const remote = {
    ...defaults,
    dictation: 'gigaam4' as const,
    showObjects: true,
    models: { ...defaults.models, deepseek: 'remote' },
  }
  const refreshed = refreshSettings(defaults, edited, remote)
  assert.equal(refreshed.showObjects, true)
  assert.deepEqual(settingsChanges(remote, refreshed), {
    cleanupPrompt: 'local',
    models: { ...remote.models, openai: 'chosen-here' },
  })
  assert.deepEqual(settingsChanges(remote, refreshSettings(defaults, defaults, remote)), {})
})
