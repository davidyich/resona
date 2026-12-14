import type { Topic } from './domain'
import { t } from './i18n'
export type CustomTaskStatus = { id: string; name: string }
export function validTaskStatuses(value: unknown): value is CustomTaskStatus[] {
  return (
    Array.isArray(value) &&
    value.length <= 32 &&
    value.every(
      (item) =>
        !!item &&
        typeof item === 'object' &&
        typeof item.id === 'string' &&
        item.id.length > 0 &&
        item.id.length <= 128 &&
        !['todo', 'active', 'done'].includes(item.id) &&
        typeof item.name === 'string' &&
        !!item.name.trim() &&
        item.name.length <= 128,
    ) &&
    new Set(value.map((item) => item.id)).size === value.length &&
    new Set(value.map((item) => item.name.trim().normalize('NFKC').toLowerCase())).size === value.length
  )
}
export function taskStatuses(custom: CustomTaskStatus[] = []) {
  return [
    { id: 'todo', name: t('К выполнению', 'To do') },
    { id: 'active', name: t('В работе', 'In progress') },
    ...custom,
    { id: 'done', name: t('Готово', 'Done') },
  ]
}
export function taskStatus(
  topic: Pick<Topic, 'status' | 'done' | 'inProgress'>,
  custom: CustomTaskStatus[] = [],
) {
  if (topic.done) return 'done'
  if (topic.status && taskStatuses(custom).some(({ id }) => id === topic.status)) return topic.status
  return topic.inProgress ? 'active' : 'todo'
}
export function statusPatch(status: string): Pick<Topic, 'status' | 'done' | 'inProgress'> {
  return {
    status,
    done: status === 'done',
    inProgress: (status !== 'todo' && status !== 'done') || undefined,
  }
}
export function nextTaskStatus(
  topic: Parameters<typeof taskStatus>[0],
  custom: CustomTaskStatus[] = [],
) {
  const statuses = taskStatuses(custom)
  return statusPatch(
    statuses[(statuses.findIndex(({ id }) => id === taskStatus(topic, custom)) + 1) % statuses.length]
      .id,
  )
}
