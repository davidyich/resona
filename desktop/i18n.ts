import { englishMessage } from './messages'

export type UiLanguage = 'ru' | 'en'

// Each window and the main process use the preference from the same vault.
// Speech recognition has its own, independent language setting.
let current: UiLanguage = 'en'
export const uiLanguage = () => current
export function setUiLanguage(value: UiLanguage) {
  current = value === 'en' ? 'en' : 'ru'
}
export const locale = () => (current === 'en' ? 'en-US' : 'ru-RU')
export const t = (ru: string, en: string) => (current === 'en' ? en : ru)

export const eraseConfirmation = () => t('Стереть мои данные', 'Erase my data')

function legacySummaryPromptFor(language: UiLanguage) {
  return language === 'en'
    ? 'Create a concise summary in English. Start with the main outcome. List decisions, open questions and next steps separately. Include task owners and deadlines when mentioned. Preserve names and technical terms. Do not invent facts.'
    : 'Составь короткую выжимку по-русски. Начни с главного результата. Отдельно перечисли решения, открытые вопросы и следующие шаги. Для задач укажи ответственных и сроки, если их назвали. Сохрани имена и английские термины. Не добавляй факты, которых нет в записи.'
}

export function summaryPromptFor(language: UiLanguage = current) {
  return language === 'en'
    ? 'Write a concise meeting summary in English. Lead with the outcome. Include only decisions, open questions, and concrete next steps supported by the transcript. For each task, include the owner and deadline only when stated. Preserve names and technical terms. Omit empty sections, small talk, and speculation.'
    : 'Составь короткую выжимку по-русски. Начни с результата. Включи только решения, открытые вопросы и конкретные следующие шаги, подтверждённые расшифровкой. Укажи ответственных и сроки, если их назвали. Сохрани имена и технические термины. Опусти пустые разделы, разговоры не по делу и догадки.'
}

export function isDefaultSummaryPrompt(prompt: string) {
  return (['ru', 'en'] as const).some(
    (language) => prompt === summaryPromptFor(language) || prompt === legacySummaryPromptFor(language),
  )
}

// Only use for app diagnostics. Never run record text or titles through this function.
export const translateMessage = (message: string) =>
  current === 'en' ? englishMessage(message) : message
