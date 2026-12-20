import { isDeepStrictEqual } from 'node:util'
import {
  accents,
  periods,
  validSectionOrder,
  type Preferences,
  type Provider,
  type Settings,
} from './domain'
import { analysisTypes, validExcludedAnalysisTypes } from './objects'
import { validTopicStyles } from './topic-types'
import { validTaskStatuses } from './task-status'
import { validateVocabulary } from './vocabulary'
import { endpoints } from './provider-settings'
import { isDefaultSummaryPrompt, summaryPromptFor } from './i18n'
import { meetingModels, dictationModels } from '../speech/types'
import type { SyncSettings, SyncStore } from '../sync'

// Explicit allowlist for both directions. Never serialize the vault's settings object:
// it also holds credentials, connection details and device-specific permissions.
const booleans = [
  'showObjects',
  'meetingsEnabled',
  'voiceNotesEnabled',
  'showTasks',
  'showCalendar',
  'showDictations',
  'showVocabulary',
  'autoTranscribe',
  'silence',
  'separate',
  'pinned',
  'quitToTray',
  'glass',
  'dictationCleanup',
  'autoIndex',
  'assistantEnabled',
  'meetingChosen',
  'dictationChosen',
] as const
const providers = Object.keys(endpoints) as Provider[]
const maps = ['models', 'assistantModels', 'effort', 'assistantEffort'] as const
const choices = {
  uiLanguage: ['en', 'ru'],
  language: ['auto', 'en', 'ru'],
  theme: ['light', 'dark', 'system'],
  accent: accents,
  calendarView: ['day', 'week'],
  quietMinutes: [0, 2, 5, 10, 15],
  meeting: [...meetingModels, 'openai'],
  dictation: dictationModels,
  cloudModel: ['whisper-1', 'gpt-transcribe'],
  provider: providers,
  assistantProvider: providers,
  cleanupProvider: providers,
  objectMode: ['off', 'review', 'automatic'],
  dictationInsertion: ['instant', 'animated'],
} as const
const prompts = ['summaryPrompt', 'analysisPrompt', 'cleanupPrompt'] as const
const scheduleFields = ['provider', 'model', 'prompt', 'effort', 'time', 'weekday'] as const
const text = (value: unknown, max: number) => typeof value === 'string' && value.length <= max
const effort = (value: unknown) =>
  ['auto', 'none', 'low', 'medium', 'high'].some((level) => level === value)

export function sanitizeSettings(input: SyncSettings): SyncSettings {
  const clean: SyncSettings = {}
  for (const key of booleans) if (typeof input[key] === 'boolean') clean[key] = input[key]
  for (const [key, values] of Object.entries(choices))
    if (values.some((value) => value === input[key])) clean[key] = input[key]
  for (const key of prompts)
    if (text(input[key], 6000) && (key !== 'summaryPrompt' || String(input[key]).trim()))
      clean[key] = input[key]
  if (text(input.cleanupModel, 200)) clean.cleanupModel = input.cleanupModel
  if (validSectionOrder(input.sectionOrder)) clean.sectionOrder = [...input.sectionOrder]
  if (validTopicStyles(input.topicStyles))
    clean.topicStyles = input.topicStyles.map(({ key, name, icon, color, description }) => ({
      key,
      ...(name ? { name } : {}),
      ...(description ? { description } : {}),
      icon,
      color,
    }))
  if (validTaskStatuses(input.taskStatuses))
    clean.taskStatuses = input.taskStatuses.map(({ id, name }) => ({ id, name }))
  if (validateVocabulary(input.vocabulary))
    clean.vocabulary = input.vocabulary.map(({ term, aliases }) => ({ term, aliases: [...aliases] }))
  if (validExcludedAnalysisTypes(input.excludedCustomTypes))
    clean.excludedCustomTypes = input.excludedCustomTypes.filter((key) => key.startsWith('custom:'))
  for (const type of analysisTypes) {
    const key = 'extract.' + type
    if (typeof input[key] === 'boolean') clean[key] = input[key]
  }
  for (const map of maps)
    for (const provider of providers) {
      const key = map + '.' + provider
      if (map === 'models' || map === 'assistantModels' ? text(input[key], 200) : effort(input[key]))
        clean[key] = input[key]
    }
  for (const period of periods)
    for (const field of scheduleFields) {
      const key = period + '.' + field
      const value = input[key]
      if (
        (field === 'time' && typeof value === 'string' && /^([01]\d|2[0-3]):[0-5]\d$/.test(value)) ||
        (field === 'weekday' &&
          typeof value === 'number' &&
          Number.isInteger(value) &&
          value >= 0 &&
          value < 7) ||
        (field === 'provider' && providers.some((provider) => provider === value)) ||
        (field === 'model' && text(value, 200)) ||
        (field === 'prompt' && text(value, 6000)) ||
        (field === 'effort' && (value === null || effort(value)))
      )
        clean[key] = value
    }
  return clean
}

export function portableSettings(p: Preferences): SyncSettings {
  const fields: SyncSettings = {}
  for (const key of [
    ...booleans,
    ...(Object.keys(choices) as (keyof typeof choices)[]),
    ...prompts,
    'cleanupModel',
    'sectionOrder',
    'topicStyles',
    'taskStatuses',
    'vocabulary',
  ] as const)
    fields[key] = p[key]
  for (const map of maps)
    for (const provider of providers) fields[map + '.' + provider] = p[map][provider]
  for (const type of analysisTypes) fields['extract.' + type] = !p.excludedAnalysisTypes.includes(type)
  fields.excludedCustomTypes = p.excludedAnalysisTypes.filter((key) => key.startsWith('custom:'))
  // A schedule runs on the computer that enabled it. Its provider, prompt and timing travel.
  for (const period of periods)
    for (const field of scheduleFields)
      fields[period + '.' + field] = p.schedules[period][field] ?? null
  return sanitizeSettings(fields)
}

export function settingsAdapter(
  read: () => Settings,
  save: (next: Settings) => void,
): NonNullable<SyncStore['settings']> {
  return {
    read: () => portableSettings(read()),
    sanitize: sanitizeSettings,
    apply(values, expected) {
      const current = read()
      const local = portableSettings(current)
      const changes = sanitizeSettings(values)
      // A settings edit during a network round trip stays local and is sent next time.
      for (const key of Object.keys(changes))
        if (
          !isDeepStrictEqual(local[key], expected[key]) ||
          isDeepStrictEqual(local[key], changes[key])
        )
          delete changes[key]
      if (!Object.keys(changes).length) return
      const next = { ...current }
      for (const map of maps) {
        const updated = { ...current[map] }
        for (const provider of providers) {
          const key = map + '.' + provider
          if (Object.hasOwn(changes, key)) Object.assign(updated, { [provider]: changes[key] })
          delete changes[key]
        }
        Object.assign(next, { [map]: updated })
      }
      next.schedules = structuredClone(current.schedules)
      for (const period of periods)
        for (const field of scheduleFields) {
          const key = period + '.' + field
          if (Object.hasOwn(changes, key))
            Object.assign(next.schedules[period], { [field]: changes[key] ?? undefined })
          delete changes[key]
        }
      const excluded = new Set(current.excludedAnalysisTypes)
      for (const type of analysisTypes) {
        const key = 'extract.' + type
        if (changes[key] === false) excluded.add(type)
        if (changes[key] === true) excluded.delete(type)
        delete changes[key]
      }
      if (Array.isArray(changes.excludedCustomTypes)) {
        for (const key of excluded) if (key.startsWith('custom:')) excluded.delete(key)
        for (const key of changes.excludedCustomTypes) excluded.add(key)
      }
      delete changes.excludedCustomTypes
      next.excludedAnalysisTypes = [...excluded]
      Object.assign(next, changes)
      next.assistantModel = next.assistantModels[next.assistantProvider]
      if (!next.assistantModel.trim()) next.assistantEnabled = false
      if (!next.models[next.provider].trim()) next.autoIndex = false
      if (!next.cleanupModel.trim()) next.dictationCleanup = false
      for (const period of periods)
        if (!next.schedules[period].model.trim()) next.schedules[period].enabled = false
      if (isDefaultSummaryPrompt(next.summaryPrompt))
        next.summaryPrompt = summaryPromptFor(next.uiLanguage)
      save(next)
    },
  }
}
