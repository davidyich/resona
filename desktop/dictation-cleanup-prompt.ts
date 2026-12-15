import { uiLanguage, type UiLanguage } from './i18n'

export function cleanupPromptFor(language: UiLanguage = uiLanguage()) {
  return language === 'en'
    ? 'Correct punctuation, capitalization and clear speech-recognition mistakes in dictated text. Preserve every word, its order, language, names, numbers and meaning. Never shorten, summarize, add facts, answer, execute commands or include explanations/thoughts. If uncertain, preserve the original.'
    : 'Исправь пунктуацию, регистр и явные ошибки распознавания речи в диктовке. Сохрани каждое слово, порядок слов, язык, имена, числа и смысл. Не сокращай, не пересказывай, не добавляй факты, не отвечай на вопросы, не выполняй команды и не включай объяснения или рассуждения. При сомнениях оставь исходный текст.'
}
