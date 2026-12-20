import { useMemo, useState, type DragEvent } from 'react'
import { CalendarDays, ListTodo, Plus, Trash2, X } from 'lucide-react'
import type { Snapshot, Topic } from '../desktop/domain'
import { defaultTaskMinutes, objectIndex, topicKey, type TopicOccurrence } from '../desktop/objects'
import { locale, t } from '../desktop/i18n'
import { taskStatus, taskStatuses, statusPatch } from '../desktop/task-status'
import { IconButton, busy, date, stamp } from './common'
import { Segments, Select } from './controls'
import { TopicEditor } from './detail'
import { saveTopic } from './topic-actions'
import { TaskStatus } from './task-fields'
import { ObjectDelete } from './objects-delete'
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
        remove={dialog.item ? () => show({ mode: 'remove', item: dialog.item! }) : undefined}
        save={async (topic, description, unlinkRelations) => {
          const result = await saveTopic(dialog.item, topic, description, unlinkRelations)
          if (result) onSaved?.(topic)
          return !!result
        }}
      />
    ) : dialog ? (
      <ObjectDelete item={dialog.item} close={close} />
    ) : null
  return {
    tasks,
    statuses: s.prefs.taskStatuses,
    edit,
    modal,
    change,
    locked,
    remove: (item: TopicOccurrence) => show({ mode: 'remove', item }),
  }
}
type Model = ReturnType<typeof useTasks>

function TaskCheck({ item, model }: { item: TopicOccurrence; model: Model }) {
  return (
    <TaskStatus
      checkbox
      topic={item.topic}
      statuses={model.statuses}
      disabled={model.locked(item)}
      onChange={(patch) => void model.change(item, patch)}
    />
  )
}

export function TasksView({ s }: { s: Snapshot }) {
  const [target, setTarget] = useState('')
  const model = useTasks(s)
  const [view, setView] = useState<'list' | 'board'>(() =>
    localStorage.getItem('tasksView') === 'board' ? 'board' : 'list',
  )
  const [project, setProject] = useState('')
  const [statusFilter, filterStatus] = useState('')
  const [tagFilter, filterTag] = useState('')
  const objects = useMemo(() => objectIndex(s.entries, s.prefs), [s.entries, s.prefs])
  const projects = [...objects.groups.values()].filter(
    (group) => group.primary.topic.type === 'project',
  )
  const statuses = taskStatuses(s.prefs.taskStatuses)
  const tags = [...new Set(model.tasks.flatMap(({ topic }) => topic.tags ?? []))]
  const tasks = model.tasks.filter(
    ({ topic }) =>
      (!project || objects.groups.get(topicKey(topic))?.links.has(project)) &&
      (!statusFilter || taskStatus(topic, s.prefs.taskStatuses) === statusFilter) &&
      (!tagFilter || topic.tags?.includes(tagFilter)),
  )
  const shortDate = new Intl.DateTimeFormat(locale(), { month: 'short', day: 'numeric' })
  function card(item: TopicOccurrence) {
    const { topic } = item
    return (
      <div
        key={taskId(item)}
        className="task-row"
        data-done={topic.done || undefined}
        draggable={!model.locked(item)}
        onDragStart={(event) => startTaskDrag(event, item)}
        onDragEnd={() => setTarget('')}
      >
        <TaskCheck item={item} model={model} />
        <button
          className="task-card-open"
          disabled={model.locked(item)}
          onClick={() => model.edit(item)}
        >
          <strong>{topic.title}</strong>
          <span>
            <CalendarDays size={12} />
            {topic.scheduledAt == null
              ? t('Без даты', 'No date')
              : (view === 'board' &&
                new Date(topic.scheduledAt).getFullYear() === new Date().getFullYear()
                  ? shortDate.format(topic.scheduledAt)
                  : date(topic.scheduledAt)) +
                ' · ' +
                stamp(topic.scheduledAt)}
            {topic.assignee && ' · ' + topic.assignee}
          </span>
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
  }
  return (
    <section className="tasks-page">
      <header className="tasks-tools">
        <Segments
          label={t('Представление', 'View')}
          options={[
            { id: 'list', label: t('Список', 'List') },
            { id: 'board', label: t('Доска', 'Board') },
          ]}
          value={view}
          onChange={(next) => {
            setView(next)
            localStorage.setItem('tasksView', next)
          }}
        />
        <Select
          className="tasks-project-filter"
          aria-label={t('Статус задачи', 'Task status')}
          value={statusFilter}
          onChange={(e) => filterStatus(e.target.value)}
        >
          <option value="">{t('Все статусы', 'All statuses')}</option>
          {statuses.map(({ id, name }) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </Select>
        {!!tags.length && (
          <Select
            className="tasks-project-filter"
            aria-label={t('Тег', 'Tag')}
            value={tagFilter}
            onChange={(e) => filterTag(e.target.value)}
          >
            <option value="">{t('Все теги', 'All tags')}</option>
            {tags.map((tag) => (
              <option key={tag} value={tag}>
                #{tag}
              </option>
            ))}
          </Select>
        )}
        {!!projects.length && (
          <Select
            className="tasks-project-filter"
            aria-label={t('Проект', 'Project')}
            value={project}
            onChange={(e) => setProject(e.target.value)}
          >
            <option value="">{t('Все проекты', 'All projects')}</option>
            {projects.map((group) => (
              <option key={group.key} value={group.key}>
                {group.primary.topic.title}
              </option>
            ))}
          </Select>
        )}
        <button
          className="primary"
          onClick={() => model.edit()}
          aria-label={t('Добавить задачу', 'Add task')}
        >
          <Plus size={15} />
          {t('Добавить', 'Add')}
        </button>
      </header>
      <div className={view === 'board' ? 'task-board' : 'task-list'}>
        {statuses.map((status) => {
          const rows = tasks.filter(
            ({ topic }) => taskStatus(topic, s.prefs.taskStatuses) === status.id,
          )
          if (view === 'list' && !rows.length) return null
          return (
            <section
              className="task-group"
              key={status.id}
              data-status={status.id}
              data-target={target === status.id || undefined}
              onDragOver={(event) => {
                if (!event.dataTransfer.types.includes(taskDragType)) return
                event.preventDefault()
                event.dataTransfer.dropEffect = 'move'
                setTarget(status.id)
                const board = event.currentTarget.parentElement
                if (view === 'board' && board) {
                  const { left, right } = board.getBoundingClientRect()
                  if (event.clientX - left < 40) board.scrollLeft -= 24
                  else if (right - event.clientX < 40) board.scrollLeft += 24
                }
              }}
              onDragLeave={(event) => {
                if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setTarget('')
              }}
              onDrop={(event) => {
                event.preventDefault()
                setTarget('')
                const item = model.tasks.find(
                  (item) => taskId(item) === event.dataTransfer.getData(taskDragType),
                )
                if (item && taskStatus(item.topic, model.statuses) !== status.id)
                  void model.change(item, statusPatch(status.id))
              }}
            >
              <h2>
                {status.name}
                <span>{rows.length}</span>
              </h2>
              {rows.map(card)}
            </section>
          )
        })}
      </div>
      {!tasks.length && view === 'list' && (
        <div className="empty task-empty">
          <ListTodo size={30} />
          <h2>{t('Задач пока нет', 'No tasks yet')}</h2>
          <button
            className="primary"
            onClick={() => model.edit()}
            aria-label={t('Добавить задачу', 'Add task')}
          >
            {t('Добавить задачу', 'Add task')}
          </button>
        </div>
      )}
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
