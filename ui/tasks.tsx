import { useMemo, useState, type DragEvent } from 'react'
import {
  ArrowUpRight,
  CalendarDays,
  Check,
  CircleCheck,
  Flag,
  Folder,
  ListTodo,
  Plus,
  Search,
  Trash2,
  X,
} from 'lucide-react'
import type { Snapshot, Topic } from '../desktop/domain'
import {
  defaultTaskMinutes,
  normalizeTopicText,
  objectIndex,
  topicKey,
  type TopicOccurrence,
} from '../desktop/objects'
import { t } from '../desktop/i18n'
import { IconButton, Modal, busy, date, stamp } from './common'
import { Segments, Select } from './controls'
import { TopicEditor } from './detail'
import { saveTopic, removeTopic } from './topic-actions'
import './tasks.css'

export const taskId = ({ entry, topic }: TopicOccurrence) => entry.id + ':' + topic.id
export const taskEnd = (task: Topic) =>
  task.scheduledAt! + (task.durationMinutes ?? defaultTaskMinutes) * 60000
export const taskDragType = 'application/x-resona-task'
export function startTaskDrag(event: DragEvent, item: TopicOccurrence) {
  event.dataTransfer.effectAllowed = 'move'
  event.dataTransfer.setData(taskDragType, taskId(item))
}
const rank = { high: 0, raised: 1, normal: 2, low: 3 }
type Dialog =
  { mode: 'edit'; item?: TopicOccurrence; start?: number } | { mode: 'remove'; item: TopicOccurrence }

export function useTasks(s: Snapshot, onSaved?: (task: Topic) => void) {
  const [dialog, show] = useState<Dialog>()
  const [pending, setPending] = useState(false)
  const tasks = useMemo(
    () =>
      !s.prefs.showTasks
        ? []
        : s.entries
            .filter((e) => !e.deleted)
            .flatMap((entry) =>
              entry.objects
                .filter((o) => o.type === 'task')
                .map((topic) => ({ entry, topic, when: entry.createdAt + topic.at })),
            )
            .sort(
              (a, b) =>
                (a.topic.scheduledAt ?? Infinity) - (b.topic.scheduledAt ?? Infinity) ||
                rank[a.topic.priority ?? 'normal'] - rank[b.topic.priority ?? 'normal'] ||
                b.when - a.when,
            ),
    [s.entries, s.prefs.showTasks],
  )
  const locked = (item: TopicOccurrence) => busy(item.entry) || s.analyzing.includes(item.entry.id)
  function edit(item?: TopicOccurrence, start?: number) {
    if (!item || !locked(item)) show({ mode: 'edit', item, start })
  }
  async function change(item: TopicOccurrence, patch: Partial<Topic>) {
    if (locked(item)) return
    await saveTopic(item, { ...item.topic, ...patch, origin: 'manual' })
  }
  const close = () => show(undefined)
  const modal =
    dialog?.mode === 'edit' ? (
      <TopicEditor
        prefs={s.prefs}
        initialType="task"
        initialSchedule={dialog.start}
        topic={dialog.item?.topic}
        entry={dialog.item?.entry}
        entries={s.entries}
        close={close}
        save={async (topic) => {
          const result = await saveTopic(dialog.item, topic)
          if (result) onSaved?.(topic)
          return !!result
        }}
      />
    ) : dialog ? (
      <Modal
        title={t('Удалить задачу?', 'Delete task?')}
        close={() => {
          if (!pending) close()
        }}
      >
        <p className="task-delete-title">{dialog.item.topic.title}</p>
        <div className="actions">
          <button className="secondary" disabled={pending} onClick={close}>
            {t('Отмена', 'Cancel')}
          </button>
          <button
            className="primary"
            disabled={pending}
            onClick={async () => {
              setPending(true)
              try {
                if (await removeTopic(dialog.item)) close()
              } finally {
                setPending(false)
              }
            }}
          >
            {t('Удалить', 'Delete')}
          </button>
        </div>
      </Modal>
    ) : null
  return {
    tasks,
    edit,
    modal,
    change,
    locked,
    remove: (item: TopicOccurrence) => show({ mode: 'remove', item }),
  }
}
type Model = ReturnType<typeof useTasks>

function TaskCheck({ item, model }: { item: TopicOccurrence; model: Model }) {
  const { done, title } = item.topic
  return (
    <button
      role="checkbox"
      className="task-check"
      aria-checked={!!done}
      aria-label={t('Выполнено', 'Done') + ' · ' + title}
      disabled={model.locked(item)}
      onClick={() => void model.change(item, { done: !done })}
    >
      <span>{done && <Check size={12} strokeWidth={3} />}</span>
    </button>
  )
}

export function TasksView({
  s,
  open,
  showDay,
}: {
  s: Snapshot
  open: (id: string, at?: number) => void
  showDay: (day: Date) => void
}) {
  const [completed, setCompleted] = useState(false)
  const [query, search] = useState('')
  const [tagFilter, setTagFilter] = useState('')
  const [projectFilter, setProjectFilter] = useState('')
  const objects = useMemo(
    () => objectIndex(s.entries, s.prefs),
    [s.entries, s.prefs.showObjects, s.prefs.showTasks],
  )
  const projects = [...objects.groups.values()].filter(
    (group) => group.primary.topic.type === 'project',
  )
  const model = useTasks(s, (topic) => {
    search('')
    setCompleted(!!topic.done)
    setTagFilter('')
    setProjectFilter('')
  })
  const needle = normalizeTopicText(query)
  const now = new Date()
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate())
  const tomorrow = new Date(today)
  tomorrow.setDate(today.getDate() + 1)
  const groups = new Map<string, TopicOccurrence[]>()
  for (const item of model.tasks) {
    const { topic, entry } = item
    if (!!topic.done !== completed) continue
    if (projectFilter && !objects.groups.get(topicKey(topic))?.links.has(projectFilter)) continue
    if (
      tagFilter &&
      !topic.tags?.some((tag) => normalizeTopicText(tag) === normalizeTopicText(tagFilter))
    )
      continue
    if (
      needle &&
      !normalizeTopicText(
        [
          topic.title,
          topic.description,
          topic.assignee,
          entry.title,
          ...[...(objects.groups.get(topicKey(topic))?.links ?? [])].map(
            (key) => objects.groups.get(key)?.primary.topic.title ?? '',
          ),
          ...(topic.tags ?? []).map((tag) => '#' + tag),
        ].join(' '),
      ).includes(needle)
    )
      continue
    const at = topic.scheduledAt
    const label = completed
      ? t('Выполненные', 'Completed')
      : at == null
        ? t('Без даты', 'Unscheduled')
        : at < +today
          ? t('Ранее', 'Earlier')
          : at < +tomorrow
            ? t('Сегодня', 'Today')
            : t('Предстоит', 'Upcoming')
    if (!groups.has(label)) groups.set(label, [])
    groups.get(label)!.push(item)
  }
  const add = () => model.edit()
  return (
    <section className="tasks-page">
      <header className="tasks-tools">
        <Segments
          label={t('Статус задачи', 'Task status')}
          options={[
            { id: 'open', label: t('Открытые', 'Open') },
            { id: 'done', label: t('Выполненные', 'Done') },
          ]}
          value={completed ? 'done' : 'open'}
          onChange={(value) => setCompleted(value === 'done')}
        />
        {!!projects.length && (
          <Select
            className="tasks-project-filter"
            aria-label={t('Проект', 'Project')}
            value={projectFilter}
            onChange={(event) => setProjectFilter(event.target.value)}
          >
            <option value="">{t('Все проекты', 'All projects')}</option>
            {projects.map((group) => (
              <option key={group.key} value={group.key}>
                {group.primary.topic.title}
              </option>
            ))}
          </Select>
        )}
        <div className="tasks-search">
          <Search size={15} />
          <input
            aria-label={t('Поиск задач', 'Search tasks')}
            placeholder={t('Поиск', 'Search')}
            value={query}
            onChange={(event) => search(event.target.value)}
          />
          {!!query && (
            <IconButton label={t('Очистить', 'Clear')} onClick={() => search('')}>
              <X size={14} />
            </IconButton>
          )}
        </div>
        <button className="primary" onClick={add}>
          <Plus size={15} />
          {t('Добавить', 'Add')}
        </button>
      </header>
      {tagFilter && (
        <div className="task-filter">
          <button
            className="task-tag"
            onClick={() => setTagFilter('')}
            aria-label={t('Снять фильтр по тегу ', 'Clear tag filter ') + tagFilter}
          >
            <span>#{tagFilter}</span>
            <X size={12} />
          </button>
        </div>
      )}
      {!groups.size && (
        <div className="empty task-empty">
          {completed ? <CircleCheck size={30} /> : <ListTodo size={30} />}
          <h2>
            {needle || tagFilter || projectFilter
              ? t('Ничего не найдено', 'No results')
              : completed
                ? t('Нет выполненных задач', 'No completed tasks')
                : t('Открытых задач нет', 'No open tasks')}
          </h2>
          {!needle && !tagFilter && !projectFilter && !completed && (
            <p>
              {t(
                'Добавляйте задачи вручную или находите поручения в записях с помощью ИИ.',
                'Add tasks yourself or use AI to find action items in recordings.',
              )}
            </p>
          )}
          <button
            className="primary"
            onClick={
              needle || tagFilter || projectFilter
                ? () => {
                    search('')
                    setTagFilter('')
                    setProjectFilter('')
                  }
                : add
            }
          >
            {needle || tagFilter || projectFilter ? (
              t('Сбросить фильтры', 'Clear filters')
            ) : (
              <>
                <Plus size={15} />
                {t('Добавить задачу', 'Add task')}
              </>
            )}
          </button>
        </div>
      )}
      {[...groups].map(([label, rows]) => (
        <section className="task-group" key={label}>
          <h2>
            {label}
            <span>{rows.length}</span>
          </h2>
          {rows.map((item) => {
            const { entry, topic } = item
            const { scheduledAt: at, priority, assignee } = topic
            return (
              <div key={taskId(item)} className="task-row" data-done={topic.done || undefined}>
                <TaskCheck item={item} model={model} />
                <div className="task-body">
                  <button
                    className="task-title"
                    disabled={model.locked(item)}
                    onClick={() => model.edit(item)}
                  >
                    {topic.title}
                  </button>
                  <div className="task-meta">
                    {priority && priority !== 'normal' && (
                      <span data-priority={priority}>
                        <Flag size={12} />
                        {priority === 'high'
                          ? t('Высокий', 'High')
                          : priority === 'raised'
                            ? t('Повышенный', 'Elevated')
                            : t('Низкий', 'Low')}
                      </span>
                    )}
                    {assignee && <span>{assignee}</span>}
                    {[...(objects.groups.get(topicKey(topic))?.links ?? [])]
                      .map((key) => objects.groups.get(key))
                      .filter((group) => group?.primary.topic.type === 'project')
                      .map((group) => (
                        <button
                          key={group!.key}
                          className="task-tag task-project"
                          aria-pressed={projectFilter === group!.key}
                          onClick={() =>
                            setProjectFilter(projectFilter === group!.key ? '' : group!.key)
                          }
                        >
                          <Folder size={12} />
                          <span>{group!.primary.topic.title}</span>
                        </button>
                      ))}
                    {topic.tags?.map((tag) => (
                      <button
                        key={tag.toLowerCase()}
                        className="task-tag"
                        aria-pressed={normalizeTopicText(tagFilter) === normalizeTopicText(tag)}
                        aria-label={t('Фильтр по тегу ', 'Filter by tag ') + tag}
                        onClick={() =>
                          setTagFilter(
                            normalizeTopicText(tagFilter) === normalizeTopicText(tag) ? '' : tag,
                          )
                        }
                      >
                        <span>#{tag}</span>
                      </button>
                    ))}
                    {!entry.objectRecord && (
                      <button className="task-source" onClick={() => open(entry.id, topic.at)}>
                        <ArrowUpRight size={13} />
                        <span>{entry.title}</span>
                      </button>
                    )}
                  </div>
                </div>
                <button
                  className="task-time"
                  disabled={(at == null || !s.prefs.showCalendar) && model.locked(item)}
                  data-hint={
                    at != null && s.prefs.showCalendar
                      ? t('Открыть в календаре', 'Show in calendar')
                      : t('Запланировать', 'Schedule')
                  }
                  onClick={() =>
                    at != null && s.prefs.showCalendar ? showDay(new Date(at)) : model.edit(item)
                  }
                >
                  <CalendarDays size={14} />
                  {at != null ? date(at) + ' · ' + stamp(at) : t('Без даты', 'No date')}
                </button>
                <IconButton
                  className="task-delete"
                  label={t('Удалить задачу', 'Delete task')}
                  disabled={model.locked(item)}
                  onClick={() => model.remove(item)}
                >
                  <Trash2 size={15} />
                </IconButton>
              </div>
            )
          })}
        </section>
      ))}
      {model.modal}
    </section>
  )
}

export function CalendarTasks({
  model,
  day,
  start,
  close,
}: {
  model: Model
  day: Date
  start: number
  close: () => void
}) {
  const unplanned = model.tasks.filter(({ topic }) => !topic.done && topic.scheduledAt == null)
  return (
    <section className="task-drawer">
      <header>
        <h2>{t('Без даты', 'Unscheduled')}</h2>
        <IconButton
          label={t('Добавить задачу', 'Add task')}
          onClick={() => model.edit(undefined, start)}
        >
          <Plus size={17} />
        </IconButton>
        <IconButton label={t('Скрыть задачи', 'Hide tasks')} onClick={close}>
          <X size={15} />
        </IconButton>
      </header>
      <p>
        {unplanned.length
          ? t(
              'Перетащите задачу на нужное время или откройте её для планирования.',
              'Drag a task to a time slot or open it to schedule it.',
            )
          : t('Нет задач без даты.', 'No unscheduled tasks.')}
      </p>
      {unplanned.map((item) => (
        <div key={taskId(item)} className="task-row">
          <TaskCheck item={item} model={model} />
          <button
            className="task-title"
            disabled={model.locked(item)}
            draggable={!model.locked(item)}
            onDragStart={(e) => startTaskDrag(e, item)}
            onClick={() => model.edit(item, start)}
          >
            {item.topic.title}
          </button>
        </div>
      ))}
      <button className="secondary task-new" onClick={() => model.edit(undefined, start)}>
        <Plus size={14} />
        {t('Задача на ', 'Task for ') + date(+day)}
      </button>
    </section>
  )
}
