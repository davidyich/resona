// Preserve the installed Large v3 files and the original 'whisper' preference.
export const whisperModels = ['whisperTurbo', 'whisperSmall', 'whisper'] as const
export const meetingModels = ['gigaam4', ...whisperModels] as const
export const dictationModels = ['parakeet', 'gigaam4'] as const
// Older installations may still use downloaded v3 weights until a new model is chosen.
export type MeetingModel = (typeof meetingModels)[number] | 'openai' | 'gigaam'
export type DictationModel = (typeof dictationModels)[number] | 'gigaam'
export type ModelId = MeetingModel | DictationModel | 'sortformer' | 'silero'
export function isMeetingModel(id: unknown): id is MeetingModel {
  return id === 'openai' || id === 'gigaam' || meetingModels.some((item) => item === id)
}
export type LocalModelId = Exclude<ModelId, 'openai'>
export type TranscriptionModelId = Exclude<ModelId, 'silero' | 'sortformer'>
export type Segment = { start: number; end: number; text: string; wordStarts?: number[] }
export type TranscribeOptions = {
  dir: string
  model: TranscriptionModelId
  meeting?: boolean
  onDevice?: (device: import('./backend').SpeechDevice) => void
  localPath?: string
  pcm: Buffer
  language: 'ru' | 'en' | 'auto'
  signal?: AbortSignal
  apiKey?: string
  cloudModel?: 'whisper-1' | 'gpt-transcribe'
}

// A bounded queue keeps a free decoder busy when neighboring phrases differ in length.
export const meetingWindowBatch = 12
export const SAMPLE_RATE = 16_000

export function speechModelLanguage(prefs: {
  language: 'ru' | 'en' | 'auto'
  uiLanguage: 'ru' | 'en'
}) {
  return prefs.language === 'auto' ? prefs.uiLanguage : prefs.language
}

export function recommendedMeeting(language: 'ru' | 'en') {
  return language === 'ru' ? 'gigaam4' : 'whisperTurbo'
}

export function recommendedDictation(language: 'ru' | 'en') {
  return language === 'ru' ? 'gigaam4' : 'parakeet'
}

// Changing a language may change an implicit default. Never silently replace a
// working installed model with a missing download, or opt into transcription.
export function speechDefaultsForLanguage(
  prefs: {
    language: 'ru' | 'en' | 'auto'
    uiLanguage: 'ru' | 'en'
    meeting: MeetingModel
    dictation: DictationModel
    meetingChosen: boolean
    dictationChosen: boolean
  },
  installed: ReadonlySet<ModelId>,
): { meeting?: MeetingModel; dictation?: DictationModel } {
  const language = speechModelLanguage(prefs)
  const meeting = recommendedMeeting(language)
  const dictation = recommendedDictation(language)
  return {
    ...(!prefs.meetingChosen &&
      prefs.meeting !== 'openai' &&
      (installed.has(meeting) || !installed.has(prefs.meeting)) && { meeting }),
    ...(!prefs.dictationChosen &&
      (installed.has(dictation) || !installed.has(prefs.dictation)) && { dictation }),
  }
}
