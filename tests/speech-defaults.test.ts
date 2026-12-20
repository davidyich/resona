import assert from 'node:assert/strict'
import test from 'node:test'
import { defaults } from '../desktop/domain'
import {
  recommendedDictation,
  recommendedMeeting,
  speechModelLanguage,
  speechDefaultsForLanguage,
} from '../speech/types'

test('Russian speech defaults to GigaAM v4 in either interface language', () => {
  for (const uiLanguage of ['ru', 'en'] as const) {
    const language = speechModelLanguage({ language: 'ru', uiLanguage })
    assert.equal(recommendedMeeting(language), 'gigaam4')
    assert.equal(recommendedDictation(language), 'gigaam4')
  }
})

test('auto speech follows interface language while explicit English takes precedence', () => {
  assert.equal(
    recommendedMeeting(speechModelLanguage({ language: 'auto', uiLanguage: 'ru' })),
    'gigaam4',
  )
  assert.equal(
    recommendedDictation(speechModelLanguage({ language: 'auto', uiLanguage: 'ru' })),
    'gigaam4',
  )
  assert.equal(
    recommendedMeeting(speechModelLanguage({ language: 'en', uiLanguage: 'ru' })),
    'whisperTurbo',
  )
  assert.equal(
    recommendedDictation(speechModelLanguage({ language: 'en', uiLanguage: 'ru' })),
    'parakeet',
  )
})

test('switching to Russian updates implicit models but preserves manual choices and installed fallbacks', () => {
  const prefs = { ...defaults, language: 'ru' as const }
  assert.deepEqual(speechDefaultsForLanguage(prefs, new Set()), {
    meeting: 'gigaam4',
    dictation: 'gigaam4',
  })
  assert.deepEqual(
    speechDefaultsForLanguage({ ...prefs, dictationChosen: true }, new Set(['gigaam4'])),
    { meeting: 'gigaam4' },
  )
  assert.deepEqual(
    speechDefaultsForLanguage({ ...prefs, meeting: 'openai' }, new Set(['parakeet'])),
    {},
  )
  assert.deepEqual(
    speechDefaultsForLanguage({ ...prefs, meetingChosen: true }, new Set(['parakeet', 'gigaam4'])),
    { dictation: 'gigaam4' },
  )
})

test('Windows prefers Vulkan for GigaAM v4 meetings and leaves dictation on CPU', async () => {
  const { backendForModel } = await import('../speech/backend')
  assert.equal(backendForModel('gigaam4', true, 'win32'), 'vulkan')
  assert.equal(backendForModel('gigaam4', false, 'win32'), 'cpu')
  assert.equal(backendForModel('gigaam4', true, 'win32', 'cpu'), 'cpu')
  assert.equal(backendForModel('gigaam4', false, 'win32', 'auto'), 'auto')
  assert.equal(backendForModel('gigaam4', true, 'darwin'), 'auto')
  for (const id of ['whisper', 'parakeet', 'whisperTurbo'] as const)
    assert.equal(backendForModel(id, true, 'win32'), 'auto')
})
