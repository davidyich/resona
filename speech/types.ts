// Preserve the installed Large v3 files and the original 'whisper' preference.
export const whisperModels = ['whisperTurbo', 'whisperSmall', 'whisper'] as const
export const meetingModels = ['gigaam4', ...whisperModels, 'gigaam'] as const
export const dictationModels = ['parakeet', 'gigaam4', 'gigaam'] as const
export type MeetingModel = (typeof meetingModels)[number] | 'openai'
export type DictationModel = (typeof dictationModels)[number]
export type ModelId = MeetingModel | DictationModel | 'sortformer' | 'silero'
export function isMeetingModel(id: unknown): id is MeetingModel {
  return id === 'openai' || meetingModels.some((item) => item === id)
}
export type LocalModelId = Exclude<ModelId, 'openai'>
export type TranscriptionModelId = Exclude<ModelId, 'silero' | 'sortformer'>
export type Segment = { start: number; end: number; text: string }
export type TranscribeOptions = {
  dir: string
  model: TranscriptionModelId
  meeting?: boolean
  pcm: Buffer
  language: 'ru' | 'en' | 'auto'
  signal?: AbortSignal
  apiKey?: string
  cloudModel?: 'whisper-1' | 'gpt-transcribe'
}

export const SAMPLE_RATE = 16_000

export function recommendedMeeting(language: 'ru' | 'en') {
  return language === 'ru' ? 'gigaam4' : 'whisperTurbo'
}

export function recommendedDictation(language: 'ru' | 'en') {
  return language === 'ru' ? 'gigaam4' : 'parakeet'
}
