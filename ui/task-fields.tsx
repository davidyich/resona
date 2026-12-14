import { useState } from 'react'
import {
  Flag,
  UserRound,
  X,
  Circle,
  CircleCheck,
  CircleDashed,
  CircleDot,
  Clock3,
  Hash,
} from 'lucide-react'
import type { Topic } from '../desktop/domain'
import { t } from '../desktop/i18n'
import {
  taskStatus,
  taskStatuses,
  statusPatch,
  nextTaskStatus,
  type CustomTaskStatus,
} from '../desktop/task-status'
import {
  defaultTaskMinutes,
  maxAssignee,
  maxTaskTags,
  maxTaskTagLength,
  taskTags,
  taskDurations,
} from '../desktop/objects'
import { IconButton } from './common'
import { DateTime, Select } from './controls'
import './task-fields.css'

type TaskValues = Pick<Topic, 'scheduledAt' | 'durationMinutes' | 'priority' | 'assignee' | 'tags'>

type Progress = Pick<Topic, 'done' | 'inProgress' | 'status'>

export function TaskStatus({
  topic,
  onChange,
  disabled,
  statuses = [],
  checkbox = false,
}: {
  topic: Progress
  onChange: (patch: Progress) => void
  disabled?: boolean
  statuses?: CustomTaskStatus[]
  checkbox?: boolean
}) {
  const value = taskStatus(topic, statuses)
  const options = taskStatuses(statuses)
  const Icon =
    value === 'done'
      ? CircleCheck
      : value === 'todo'
        ? Circle
        : value === 'active'
          ? CircleDashed
          : CircleDot
  const name = options.find(({ id }) => id === value)!.name
  if (checkbox)
    return (
      <button
        type="button"
        className="task-check"
        role="checkbox"
        aria-checked={value === 'done' ? true : value === 'todo' ? false : 'mixed'}
        aria-label={name + ' · ' + t('Следующий статус', 'Next status')}
        data-hint={name}
        data-status={value}
        disabled={disabled}
        onClick={() => onChange(nextTaskStatus(topic, statuses))}
      >
        <Icon size={18} />
      </button>
    )
  return (
    <Select
      className={'task-status task-status-' + value}
      leadingIcon={<Icon size={15} />}
      aria-label={t('Статус задачи', 'Task status')}
      value={value}
      disabled={disabled}
      onChange={({ target }) => onChange(statusPatch(target.value))}
    >
      {options.map(({ id, name }) => (
        <option key={id} value={id}>
          {name}
        </option>
      ))}
    </Select>
  )
}

function localInput(ms?: number) {
  if (ms == null) return ''
  return new Date(ms - new Date(ms).getTimezoneOffset() * 60000).toISOString().slice(0, 16)
}

export function TaskFields({
  value,
  onChange,
  onValidityChange,
}: {
  value: TaskValues
  onChange: (value: TaskValues) => void
  onValidityChange?: (valid: boolean) => void
}) {
  const [reset, setReset] = useState(0)
  const [tags, setTags] = useState(value.tags ?? [])
  const [tagDraft, setTagDraft] = useState('')
  const [dateValid, setDateValid] = useState(true)
  const { scheduledAt, durationMinutes, priority, assignee } = value
  const allTags = taskTags([...tags, ...tagDraft.split(',')])
  const tagsValid =
    allTags.length <= maxTaskTags && allTags.every((tag) => tag.length <= maxTaskTagLength)
  function updateTags(nextTags: string[], draft: string) {
    const next = taskTags([...nextTags, ...draft.split(',')])
    setTags(nextTags)
    setTagDraft(draft)
    patch({ tags: next.length ? next : undefined })
    onValidityChange?.(
      dateValid && next.length <= maxTaskTags && next.every((tag) => tag.length <= maxTaskTagLength),
    )
  }
  function validateDate(valid: boolean) {
    setDateValid(valid)
    onValidityChange?.(valid && tagsValid)
  }
  const assign = t('Ответственный', 'Assignee')
  const schedule = t('Запланировать', 'Schedule')
  function patch(update: TaskValues) {
    onChange({ ...value, ...update })
  }
  return (
    <div className="task-fields">
      <div className="task-tags-field">
        <div className="task-tags-editor">
          <Hash size={15} />
          {tags.map((tag) => (
            <button
              type="button"
              className="task-tag"
              key={tag.toLowerCase()}
              aria-label={t('Удалить тег ', 'Remove tag ') + tag}
              onClick={() =>
                updateTags(
                  tags.filter((item) => item !== tag),
                  tagDraft,
                )
              }
            >
              <span>#{tag}</span>
              <X size={12} />
            </button>
          ))}
          <input
            value={tagDraft}
            aria-label={t('Теги', 'Tags')}
            aria-invalid={!tagsValid || undefined}
            placeholder={tags.length ? t('Ещё тег', 'Add tag') : t('Добавить теги', 'Add tags')}
            onChange={(event) => {
              const raw = event.target.value
              if (raw.includes(',')) {
                const parts = raw.split(',')
                const draft = parts.pop() ?? ''
                updateTags(taskTags([...tags, ...parts]), draft)
              } else updateTags(tags, raw)
            }}
            onBlur={(event) => {
              // Submitting already includes the draft. Avoid moving the submit
              // button under the pointer if a chip would wrap to another row.
              if (event.relatedTarget instanceof HTMLButtonElement) return
              updateTags(allTags, '')
            }}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing) return
              if (event.key === 'Enter' || event.key === ',') {
                event.preventDefault()
                updateTags(allTags, '')
              } else if (event.key === 'Backspace' && !tagDraft && tags.length) {
                event.preventDefault()
                updateTags(tags.slice(0, -1), tags.at(-1)!)
              }
            }}
          />
        </div>
        {!tagsValid && (
          <p className="task-tags-error" role="status">
            {t(
              `До ${maxTaskTags} тегов, каждый до ${maxTaskTagLength} символов.`,
              `Up to ${maxTaskTags} tags, ${maxTaskTagLength} characters each.`,
            )}
          </p>
        )}
      </div>
      <div className="task-when">
        <DateTime
          key={reset}
          value={localInput(scheduledAt)}
          aria-label={t('Дата и время задачи', 'Task date and time')}
          placeholder={schedule}
          onInput={(event) => {
            const field = event.currentTarget
            queueMicrotask(() => {
              if (field.isConnected) validateDate(field.validity.valid)
            })
          }}
          onChange={(event) => {
            const raw = event.target.value
            if (raw) validateDate(true)
            patch({ scheduledAt: raw ? new Date(raw).getTime() : undefined })
          }}
        />
        {scheduledAt != null && (
          <IconButton
            type="button"
            label={t('Убрать из календаря', 'Unschedule')}
            onClick={() => {
              setReset(reset + 1)
              validateDate(true)
              patch({ scheduledAt: undefined })
            }}
          >
            <X size={14} />
          </IconButton>
        )}
      </div>
      <Select
        leadingIcon={<Clock3 size={15} />}
        value={durationMinutes ?? defaultTaskMinutes}
        aria-label={t('Длительность', 'Duration')}
        onChange={(event) => patch({ durationMinutes: Number(event.target.value) })}
      >
        {taskDurations.map((minutes) => (
          <option key={minutes} value={minutes}>
            {minutes}
            {t(' мин', ' min')}
          </option>
        ))}
      </Select>
      <div className="task-assignee">
        <UserRound size={15} />
        <input
          aria-label={assign}
          placeholder={assign}
          maxLength={maxAssignee}
          value={assignee ?? ''}
          onChange={(event) => patch({ assignee: event.target.value || undefined })}
        />
      </div>
      <Select
        value={priority ?? 'normal'}
        leadingIcon={<Flag size={14} />}
        aria-label={t('Приоритет', 'Priority')}
        onChange={(event) => patch({ priority: event.target.value as Topic['priority'] })}
      >
        <option value="raised">{t('Повышенный', 'Elevated')}</option>
        <option value="high">{t('Высокий', 'High')}</option>
        <option value="normal">{t('Обычный', 'Normal')}</option>
        <option value="low">{t('Низкий', 'Low')}</option>
      </Select>
    </div>
  )
}
