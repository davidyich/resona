import { SAMPLE_RATE, type Segment, type TranscribeOptions } from './types.js'

export function normalizeSegment(
  start: number,
  end: number,
  text: string,
  duration: number,
): Segment | undefined {
  const trimmed = text.trim()
  if (!trimmed || !Number.isFinite(start) || !Number.isFinite(end)) return undefined
  const from = Math.max(0, Math.min(duration, Math.round(start)))
  const to = Math.max(from, Math.min(duration, Math.round(end)))
  return { start: from, end: to, text: trimmed }
}

export async function transcribeOpenAI({
  pcm,
  language,
  apiKey,
  signal,
  cloudModel = 'whisper-1',
}: TranscribeOptions): Promise<Segment[]> {
  signal?.throwIfAborted()
  if (!apiKey?.trim()) throw new Error('OpenAI API key is required')
  const header = Buffer.alloc(44)
  header.write('RIFF', 0)
  header.writeUInt32LE(pcm.length + 36, 4)
  header.write('WAVEfmt ', 8)
  header.writeUInt32LE(16, 16)
  header.writeUInt16LE(1, 20)
  header.writeUInt16LE(1, 22)
  header.writeUInt32LE(SAMPLE_RATE, 24)
  header.writeUInt32LE(SAMPLE_RATE * 2, 28)
  header.writeUInt16LE(2, 32)
  header.writeUInt16LE(16, 34)
  header.write('data', 36)
  header.writeUInt32LE(pcm.length, 40)
  const form = new FormData()
  form.set('file', new Blob([header, new Uint8Array(pcm)], { type: 'audio/wav' }), 'audio.wav')
  form.set('model', cloudModel)
  if (cloudModel === 'whisper-1') {
    form.set('response_format', 'verbose_json')
    form.set('timestamp_granularities[]', 'segment')
    if (language !== 'auto') form.set('language', language)
  } else {
    form.set('response_format', 'json')
    for (const code of language === 'auto' ? ['ru', 'en'] : [language]) form.append('languages[]', code)
  }

  const timeout = AbortSignal.timeout(15 * 60 * 1000)
  const response = await fetch('https://api.openai.com/v1/audio/transcriptions', {
    method: 'POST',
    redirect: 'error',
    headers: { Authorization: `Bearer ${apiKey.trim()}` },
    body: form,
    signal: signal ? AbortSignal.any([signal, timeout]) : timeout,
  })
  if (!response.ok) {
    await response.body?.cancel()
    throw new Error(`OpenAI transcription failed (HTTP ${response.status})`)
  }
  const result = (await response.json()) as { segments?: Segment[]; text?: string }
  signal?.throwIfAborted()
  const duration = Math.round((pcm.length * 500) / SAMPLE_RATE)
  const segments = (result.segments ?? []).flatMap(
    ({ start, end, text }) => normalizeSegment(start * 1000, end * 1000, text, duration) ?? [],
  )
  return segments.length || !result.text?.trim()
    ? segments
    : [{ start: 0, end: duration, text: result.text.trim() }]
}
