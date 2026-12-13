export type ModelId = 'whisper' | 'parakeet' | 'gigaam' | 'gigaam4' | 'sortformer' | 'silero' | 'openai'
export type LocalModelId = Exclude<ModelId, 'openai'>
export type TranscriptionModelId = Exclude<ModelId, 'silero' | 'sortformer'>
export type Segment = { start: number; end: number; text: string }
export type TranscribeOptions = {
  dir: string
  model: TranscriptionModelId
  pcm: Buffer
  language: 'ru' | 'en' | 'auto'
  signal?: AbortSignal
  apiKey?: string
  cloudModel?: 'whisper-1' | 'gpt-transcribe'
}

export const SAMPLE_RATE = 16_000
