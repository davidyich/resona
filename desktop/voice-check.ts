import { gunzipSync } from 'node:zlib'
import sample from '../assets/voice-test.json'
import { listModels, transcribe, type ModelId, type TranscribeOptions } from '../speech'
import { SpeechActivity } from '../speech/runtime'
import { samplesFromPCM } from '../speech/activity'

type Options = {
  apiKey?: string
  cloudModel?: TranscribeOptions['cloudModel']
  language?: TranscribeOptions['language']
}

function audio(language: 'ru' | 'en') {
  return gunzipSync(Buffer.from(sample[language], 'base64'))
}

export async function checkVoice(dir: string, model: ModelId, options: Options = {}): Promise<string> {
  if (model === 'openai' && !options.apiKey?.trim())
    throw Error('Добавьте ключ OpenAI для проверки модели.')
  if (model !== 'openai') {
    const installed = (await listModels(dir)).some((item) => item.id === model && item.installed)
    if (!installed) throw Error('Сначала скачайте выбранную модель.')
  }

  if (model === 'silero') {
    const activity = new SpeechActivity()
    try {
      await activity.open(dir, true, false)
      const sample = samplesFromPCM(Buffer.concat([audio('ru'), Buffer.alloc(48000), audio('en')]))
      const regions = await activity.detect(sample, 0)
      if (!regions.some((r, i) => i > 0 && r.first - regions[i - 1].end > 8000))
        throw Error('Не удалось обнаружить паузу в тестовой записи.')
      return 'Речь и пауза распознаны.'
    } finally {
      activity.close()
    }
  }
  if (model === 'sortformer') {
    const activity = new SpeechActivity()
    try {
      await activity.open(dir, false, true)
      const input = samplesFromPCM(Buffer.concat([audio('ru'), Buffer.alloc(16_000), audio('en')]))
      const turns = await activity.separate(input, 0, [{ first: 0, end: input.length }], input.length)
      if (new Set(turns.map((turn) => turn.speaker)).size < 2)
        throw Error('Модель не разделила два голоса в тестовой записи.')
      return 'Разделение спикеров работает. Тестовые голоса различены.'
    } finally {
      activity.close()
    }
  }
  const language = options.language === 'en' && model !== 'gigaam' ? 'en' : 'ru'
  let hardware = ''
  const result = await transcribe({
    meeting: model === 'gigaam4',
    onDevice: ({ backend, device, gpu }) => {
      hardware = ' · ' + (gpu ? 'GPU' : 'CPU') + ' · ' + (gpu ? backend + ' · ' : '') + device
    },
    dir,
    model,
    pcm: audio(language),
    language,
    apiKey: options.apiKey,
    cloudModel: options.cloudModel,
  })
  const text = result
    .map((segment) => segment.text)
    .join(' ')
    .trim()
  if (!text) throw Error('Модель не распознала речь в тестовой записи.')
  const expected = language === 'ru' ? ['здравств', 'добр', 'утр'] : ['speech', 'recognition', 'test']
  const normalized = text.toLowerCase()
  if (expected.filter((word) => normalized.includes(word)).length < 2) {
    throw Error('Тестовая фраза распознана с ошибками: «' + text.slice(0, 180) + '»')
  }
  return 'Распознавание работает. Тестовая запись: «' + text.slice(0, 180) + '»' + hardware
}
