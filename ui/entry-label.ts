import { ClipboardList } from 'lucide-react'
import type { Entry } from '../desktop/domain'
import { t } from '../desktop/i18n'

export const SummaryIcon = ClipboardList

export function importHint(entry: Pick<Entry, 'source' | 'incompleteAudio'>) {
  if (entry.incompleteAudio)
    return t(
      'При чтении файла обнаружена ошибка. Сохранили доступный звук, но часть записи могла не импортироваться. Проверьте запись.',
      'An error occurred while reading the file. The available audio was saved, but part of the recording may be missing. Check the recording.',
    )
  return entry.source === 'Импорт'
    ? t('Добавлено из аудио- или видеофайла.', 'Imported from an audio or video file.')
    : undefined
}

export function entryKind(entry: Pick<Entry, 'kind' | 'dayKey'>) {
  return entry.dayKey ? 'summary' : entry.kind
}

export function summaryLabel(entry: Pick<Entry, 'digestKey'>) {
  return entry.digestKey?.startsWith('weekly/')
    ? t('Итоги недели', 'Weekly summary')
    : t('Итоги дня', 'Daily summary')
}
