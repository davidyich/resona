import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Link2, Search } from 'lucide-react'
import type { Preferences, Topic } from '../desktop/domain'
import { topicName } from '../desktop/domain'
import { normalizeTopicText, topicTypeKey } from '../desktop/objects'
import { t } from '../desktop/i18n'
import { usePanel } from './controls'
import { TopicSymbol } from './topic-symbol'
import './recording-object-picker.css'

export function RecordingObjectPicker({
  choices,
  prefs,
  disabled,
  onPick,
}: {
  choices: Topic[]
  prefs: Preferences
  disabled: boolean
  onPick: (topic: Topic) => void
}) {
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [active, setActive] = useState(0)
  const { group, trigger, panel } = usePanel(open, () => setOpen(false))
  const input = useRef<HTMLInputElement>(null)
  const id = useId()
  const needle = normalizeTopicText(query)
  const matches = useMemo(() => {
    const results: Topic[] = []
    if (open)
      for (const topic of choices) {
        if (
          needle &&
          ![topic.title, ...(topic.aliases ?? []), topic.customType ?? topicName(topic.type)].some(
            (value) => normalizeTopicText(value).includes(needle),
          )
        )
          continue
        results.push(topic)
        if (results.length === 30) break
      }
    return results
  }, [open, choices, needle])
  const index = Math.min(active, Math.max(0, matches.length - 1))
  const label = t('Связать с объектом', 'Link to object')
  useEffect(() => {
    if (disabled) setOpen(false)
  }, [disabled])
  useLayoutEffect(() => {
    if (open) input.current?.focus()
  }, [open])
  useLayoutEffect(() => {
    if (open)
      panel.current?.querySelector(`[data-index="${index}"]`)?.scrollIntoView({ block: 'nearest' })
  }, [open, index, panel])
  function pick(topic: Topic) {
    setOpen(false)
    trigger.current?.focus({ preventScroll: true })
    onPick(topic)
  }
  return (
    <div ref={group} className="recording-object-picker">
      <button
        ref={trigger}
        type="button"
        className="icon"
        data-hint={label}
        aria-label={label}
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-controls={open ? id : undefined}
        disabled={disabled}
        onClick={() => {
          setQuery('')
          setActive(0)
          setOpen(!open)
        }}
      >
        <Link2 size={16} />
      </button>
      {open && (
        <div
          ref={panel}
          popover="manual"
          className="recording-object-picker-panel"
          onKeyDown={(event) => {
            if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
              event.preventDefault()
              setActive(
                Math.max(0, Math.min(matches.length - 1, index + (event.key === 'ArrowDown' ? 1 : -1))),
              )
              input.current?.focus()
            } else if (event.key === 'Enter' && event.target === input.current) {
              event.preventDefault()
              if (matches[index]) pick(matches[index])
            }
          }}
        >
          <div className="recording-object-picker-search">
            <Search size={15} aria-hidden />
            <input
              ref={input}
              value={query}
              placeholder={t('Поиск объектов', 'Search objects')}
              aria-label={label}
              role="combobox"
              aria-autocomplete="list"
              aria-expanded
              aria-controls={id}
              aria-activedescendant={matches[index] ? `${id}-${index}` : undefined}
              onChange={(event) => {
                setQuery(event.target.value)
                setActive(0)
              }}
            />
          </div>
          <div id={id} role="listbox" aria-label={label} className="recording-object-picker-results">
            {matches.map((topic, i) => (
              <button
                key={topic.id}
                id={`${id}-${i}`}
                data-index={i}
                type="button"
                role="option"
                aria-selected={i === index}
                tabIndex={-1}
                onMouseMove={() => setActive(i)}
                onClick={() => pick(topic)}
              >
                <TopicSymbol typeKey={topicTypeKey(topic)} styles={prefs.topicStyles} size={16} />
                <span>{topic.title}</span>
                <small>{topic.customType ?? topicName(topic.type)}</small>
              </button>
            ))}
            {!matches.length && <p role="status">{t('Объекты не найдены', 'No objects found')}</p>}
          </div>
        </div>
      )}
    </div>
  )
}
