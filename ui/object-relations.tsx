import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { Link2, Plus, Search, X, ArrowUpRight } from 'lucide-react'
import { TopicSymbol, typeSelectIcons } from './topic-symbol'
import type { Preferences, Topic, TopicType } from '../desktop/domain'
import { objectLabels, topicName } from '../desktop/domain'
import { maxTopicLinks, maxTopicTitle, normalizeTopicText, topicTypeKey } from '../desktop/objects'
import { t } from '../desktop/i18n'
import { Select } from './controls'
import './objects.css'

export function ObjectRelations({
  objects,
  created,
  incoming,
  inspect,
  tasksEnabled,
  value,
  onChange,
  onRemoveIncoming,
  onCreate,
  customTypes,
  styles,
  disabled,
}: {
  objects: Topic[]
  created: Topic[]
  incoming: Topic[]
  inspect?: (item: Topic) => void
  tasksEnabled: boolean
  value: string[]
  onChange: (ids: string[]) => void
  onRemoveIncoming: (id: string) => void
  onCreate: (title: string, type: TopicType, customType?: string) => void
  customTypes: string[]
  styles: Preferences['topicStyles']
  disabled?: boolean
}) {
  const id = useId()
  const field = useRef<HTMLInputElement>(null)
  const popup = useRef<HTMLDivElement>(null)
  const group = useRef<HTMLDivElement>(null)
  const [query, search] = useState('')
  const [open, expand] = useState(false)
  const [active, activate] = useState(0)
  const [type, setType] = useState('all')
  const needle = normalizeTopicText(query)
  const selected = new Set([...value, ...incoming.map((object) => object.id)])
  const types = [
    { key: 'all', label: t('Все типы', 'All types') },
    ...(['project', 'person', 'term', 'fact', 'task'] as const)
      .filter((key) => key !== 'task' || tasksEnabled)
      .map((key) => ({
        key,
        label: topicName(key),
      })),
    ...customTypes.map((name) => ({ key: 'custom:' + normalizeTopicText(name), label: name })),
  ]
  const matches = objects.filter(
    (object) =>
      !selected.has(object.id) &&
      (type === 'all' || topicTypeKey(object) === type) &&
      (!needle ||
        normalizeTopicText(
          object.title +
            ' ' +
            (object.aliases ?? []).join(' ') +
            ' ' +
            (object.customType ?? objectLabels[object.type]),
        ).includes(needle)),
  )
  const choices = matches.slice(0, 60)
  const creationTypes =
    !needle || value.length >= maxTopicLinks
      ? []
      : types.filter(
          ({ key }) =>
            key !== 'all' &&
            (type === 'all' || type === key) &&
            !objects.some(
              (object) =>
                topicTypeKey(object) === key &&
                [object.title, ...(object.aliases ?? [])].some(
                  (name) => normalizeTopicText(name) === needle,
                ),
            ),
        )
  const total = choices.length + creationTypes.length
  const activeIndex = Math.min(active, Math.max(0, total - 1))
  useLayoutEffect(() => {
    const panel = popup.current
    const anchor = group.current
    if (!open || !panel || !anchor) return
    function place() {
      if (!panel || !anchor) return
      const rect = anchor.getBoundingClientRect()
      const availableBelow = window.innerHeight - rect.bottom - 16
      const availableAbove = rect.top - 16
      const upward = availableBelow < 180 && availableAbove > availableBelow
      const available = Math.max(70, Math.min(260, upward ? availableAbove : availableBelow))
      panel.style.width = `${Math.min(rect.width, window.innerWidth - 24)}px`
      panel.style.maxHeight = `${available}px`
      panel.style.left = `${Math.max(12, Math.min(rect.left, window.innerWidth - rect.width - 12))}px`
      panel.style.top = `${upward ? rect.top - Math.min(panel.scrollHeight, available) - 5 : rect.bottom + 5}px`
    }
    panel.showPopover()
    place()
    window.addEventListener('resize', place)
    window.addEventListener('scroll', place, true)
    return () => {
      window.removeEventListener('resize', place)
      window.removeEventListener('scroll', place, true)
      if (panel.isConnected && panel.matches(':popover-open')) panel.hidePopover()
    }
  }, [open, query, type, value.length])
  useEffect(() => {
    if (open) document.getElementById(id + '-' + activeIndex)?.scrollIntoView({ block: 'nearest' })
  }, [open, activeIndex, query, type, id])
  const label = (object: Topic) => object.customType ?? objectLabels[object.type]
  function choose(index: number) {
    const object = choices[index]
    if (object) onChange([...value, object.id])
    else {
      const target = creationTypes[index - choices.length]?.key
      if (!target) return
      const customType = customTypes.find((name) => 'custom:' + normalizeTopicText(name) === target)
      onCreate(query.trim(), customType ? 'custom' : (target as TopicType), customType)
    }
    search('')
    activate(0)
    field.current?.focus()
    expand(false)
  }
  return (
    <section className="object-relations" aria-label={t('Связи', 'Relations')}>
      <div className="object-field-label">
        <Link2 size={14} />
        <span>{t('Проекты и связи', 'Projects and relations')}</span>
      </div>
      <div
        ref={group}
        className="object-combobox"
        onKeyDown={(event) => {
          if (event.key === 'Escape' && open) {
            event.preventDefault()
            event.stopPropagation()
            expand(false)
            field.current?.focus()
          }
        }}
        onBlur={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget as Node | null)) expand(false)
        }}
      >
        <div className="object-combobox-input">
          <Search size={15} />
          <input
            ref={field}
            role="combobox"
            aria-expanded={open}
            aria-controls={id}
            aria-autocomplete="list"
            aria-activedescendant={open && total ? id + '-' + activeIndex : undefined}
            aria-label={t('Найти или создать связанный объект', 'Find or create a related object')}
            disabled={disabled || value.length >= maxTopicLinks}
            value={query}
            maxLength={maxTopicTitle}
            placeholder={t('Найти или создать…', 'Find or create…')}
            onFocus={() => expand(true)}
            onClick={() => expand(true)}
            onChange={(event) => {
              search(event.target.value)
              activate(0)
              expand(true)
            }}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing) return
              if (event.key === 'Escape' && open) {
                event.preventDefault()
                event.stopPropagation()
                expand(false)
              } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
                event.preventDefault()
                expand(true)
                activate(
                  (activeIndex + (event.key === 'ArrowDown' ? 1 : -1) + Math.max(1, total)) %
                    Math.max(1, total),
                )
              } else if (event.key === 'Enter' && open) {
                event.preventDefault()
                if (total) choose(activeIndex)
              }
            }}
          />
          <Select
            aria-label={t('Тип связанного объекта', 'Related object type')}
            value={type}
            {...typeSelectIcons(styles, type)}
            disabled={disabled || value.length >= maxTopicLinks}
            onClick={() => expand(false)}
            onChange={(event) => {
              queueMicrotask(() => field.current?.focus())
              setType(event.target.value)
              activate(0)
              expand(true)
            }}
          >
            {types.map((type) => (
              <option key={type.key} value={type.key}>
                {type.label}
              </option>
            ))}
          </Select>
        </div>
        {open && (
          <div
            ref={popup}
            popover="manual"
            className="object-combobox-results"
            id={id}
            role="listbox"
            aria-label={t('Объекты', 'Objects')}
          >
            {choices.map((object, index) => (
              <button
                type="button"
                role="option"
                id={id + '-' + index}
                aria-selected={index === activeIndex}
                key={object.id}
                tabIndex={-1}
                onPointerMove={() => activate(index)}
                onPointerDown={(event) => event.preventDefault()}
                onClick={() => choose(index)}
              >
                <span>
                  {object.title}
                  <small>{[label(object), ...(object.aliases ?? [])].join(' · ')}</small>
                </span>
                <Plus size={14} />
              </button>
            ))}
            {creationTypes.map(({ key, label }, offset) => {
              const index = choices.length + offset
              return (
                <button
                  key={key}
                  type="button"
                  role="option"
                  id={id + '-' + index}
                  aria-selected={activeIndex === index}
                  tabIndex={-1}
                  onPointerMove={() => activate(index)}
                  onPointerDown={(event) => event.preventDefault()}
                  onClick={() => choose(index)}
                >
                  <Plus size={15} />
                  <span>
                    {label} · {t('Создать «', 'Create “') + query.trim() + t('»', '”')}
                  </span>
                </button>
              )
            })}
            {!total && <p>{t('Нет доступных объектов', 'No available objects')}</p>}
            {matches.length > choices.length && <p>{t('Уточните поиск', 'Refine your search')}</p>}
          </div>
        )}
      </div>
      {!!selected.size && (
        <ul className="object-relation-chips">
          {[...selected].map((key) => {
            const object = objects.find((object) => object.id === key)
            const editable = value.includes(key)
            const title = object?.title ?? t('Недоступный объект', 'Unavailable object')
            const content = (
              <>
                {object ? (
                  <TopicSymbol typeKey={topicTypeKey(object)} styles={styles} size={14} />
                ) : (
                  <Link2 size={14} />
                )}
                <span>{title}</span>
              </>
            )
            return (
              <li
                key={key}
                data-hint={object && (editable ? label(object) : t('Входящая связь', 'Incoming link'))}
              >
                {object && inspect && !created.includes(object) ? (
                  <button
                    type="button"
                    className="object-relation-link"
                    onClick={() => inspect(object)}
                  >
                    {content}
                    <ArrowUpRight size={13} />
                  </button>
                ) : (
                  <span className="object-relation-link">{content}</span>
                )}
                <button
                  type="button"
                  disabled={disabled}
                  aria-label={t('Убрать связь с ', 'Unlink ') + title}
                  onClick={() =>
                    editable ? onChange(value.filter((id) => id !== key)) : onRemoveIncoming(key)
                  }
                >
                  <X size={13} />
                </button>
              </li>
            )
          })}
        </ul>
      )}
      {value.length >= maxTopicLinks && (
        <small>{t('Достигнут предел связей', 'Relation limit reached')}</small>
      )}
    </section>
  )
}
