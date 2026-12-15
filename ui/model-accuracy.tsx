import type { Preferences } from '../desktop/domain'
import { locale, t } from '../desktop/i18n'
import {
  dictationModels,
  meetingModels,
  recommendedDictation,
  recommendedMeeting,
  type TranscriptionModelId,
} from '../speech/types'

type Language = 'ru' | 'en'
type Choice = Pick<Preferences, 'language' | 'uiLanguage'>
type Benchmark = {
  words: number
  seconds: number
  runs: Partial<Record<TranscriptionModelId, { errors: number; elapsed: number }>>
}

// The same 100 FLEURS clips per language. Timings are seconds of recognition on M5.
// See docs/speech-benchmarks.md for sampling, weights and scoring.
const results: Record<Language, Benchmark> = {
  ru: {
    words: 1984,
    seconds: 1208.46,
    runs: {
      gigaam4: { errors: 73, elapsed: 10.413 },
      gigaam: { errors: 84, elapsed: 10.208 },
      parakeet: { errors: 86, elapsed: 27.533 },
      whisper: { errors: 71, elapsed: 238.537 },
      whisperTurbo: { errors: 75, elapsed: 109.628 },
      whisperSmall: { errors: 211, elapsed: 64.78 },
    },
  },
  en: {
    words: 2177,
    seconds: 993.94,
    runs: {
      gigaam4: { errors: 125, elapsed: 9.019 },
      parakeet: { errors: 115, elapsed: 19.568 },
      whisperTurbo: { errors: 118, elapsed: 90.382 },
      whisperSmall: { errors: 164, elapsed: 50.733 },
      whisper: { errors: 113, elapsed: 194.265 },
    },
  },
}

const benchmarkLanguage = (prefs: Choice) =>
  prefs.language === 'auto' ? prefs.uiLanguage : prefs.language

export function meetingChoices(prefs: Choice): (typeof meetingModels)[number][] {
  const preferred = recommendedMeeting(benchmarkLanguage(prefs))
  return [preferred, ...meetingModels.filter((id) => id !== preferred)]
}

export function dictationChoices(prefs: Choice): (typeof dictationModels)[number][] {
  const preferred = recommendedDictation(benchmarkLanguage(prefs))
  return [preferred, ...dictationModels.filter((id) => id !== preferred)]
}

function grade(rate: number) {
  const grades = ['A+', 'A', 'A−', 'B+', 'B', 'B−', 'C+', 'C', 'C−', 'D']
  const index = [3.16, 3.97, 5, 6.3, 7.94, 10, 12.6, 15.85, 20, 30].findIndex((limit) => rate < limit)
  return grades[index] ?? 'F'
}

export function modelRating(id: string, prefs: Choice) {
  if (!id) return null
  const language = benchmarkLanguage(prefs)
  const { words, seconds, runs } = results[language]
  const label = language === 'ru' ? t('Русский', 'Russian') : t('Английский', 'English')
  if (id === 'gigaam' && language === 'en')
    return <span className="model-score">{t('Только русский', 'Russian only')}</span>
  const run = runs[id as TranscriptionModelId]
  if (!run)
    return (
      <span className="model-score">
        {label} · {t('Нет замера', 'Not tested')}
      </span>
    )
  const rate = (100 * run.errors) / words
  const percent = rate.toLocaleString(locale(), { maximumFractionDigits: 2 })
  const speed = 1 + [8, 16, 32, 64].filter((factor) => seconds / run.elapsed >= factor).length
  return (
    <span
      className="model-score"
      data-hint={t(
        'Ошибки в словах на 100 фразах FLEURS. Чем меньше, тем лучше. Скорость от 1 до 5 по замерам на Apple M5. На вашем устройстве она может отличаться.',
        'Word error rate on 100 FLEURS clips. Lower is better. Speed is rated from 1 to 5 on Apple M5 and may vary on your device.',
      )}
    >
      {label} · <b>{grade(rate)}</b> ({percent}
      {t(' % ошибок', '% error')}) · {t('Скорость', 'Speed')} <b>{speed}/5</b>
    </span>
  )
}
