import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { Check } from 'lucide-react'
import type { Entry, Snapshot, Topic } from '../desktop/domain'
import { objectLabels, topicName } from '../desktop/domain'
import { topicEnabled, topicTypeKey } from '../desktop/objects'
import { t } from '../desktop/i18n'
import { Select } from './controls'
import './suggestions.css'

export function pendingItems(e: Entry, s: Snapshot) {
  return e.kind !== 'dictation' && s.prefs.objectMode !== 'off'
    ? (e.suggestions?.filter((item) => topicEnabled(s.prefs, item)) ?? [])
    : []
}

export function Suggestions({
  entry,
  topics,
  locked,
  unsaved,
}: {
  entry: Entry
  topics: Topic[]
  locked: boolean
  unsaved: boolean
}) {
  const [actionHost, setActionHost] = useState<HTMLElement | null>(null)
  useEffect(() => {
    setActionHost(document.getElementById('suggestions-actions'))
  }, [])
  const [selected, setSelected] = useState<Set<string>>(new Set())
  const [filter, setFilter] = useState('all')
  const anchor = useRef<number | null>(null)
  const drag = useRef<{ start: number; checked: boolean; initial: Set<string> } | null>(null)
  const list = useRef<HTMLDivElement>(null)
  const pointer = useRef('mouse')
  const [posting, setBusy] = useState(false)
  const busy = posting || locked || unsaved
  const [rejecting, setRejecting] = useState(false)
  const [error, setError] = useState('')
  const types = [
    ...new Map(
      topics.map((topic) => [topicTypeKey(topic), topic.customType ?? objectLabels[topic.type]]),
    ).entries(),
  ]
  const currentFilter = types.some(([key]) => key === filter) ? filter : 'all'
  const visible = topics.filter(
    (topic) => currentFilter === 'all' || topicTypeKey(topic) === currentFilter,
  )
  const linkCount = topics.filter((topic) => topic.existingId && selected.has(topic.id)).length
  const confirmLabel =
    linkCount === 0
      ? t('Добавить', 'Add')
      : linkCount === selected.size
        ? t('Связать', 'Link')
        : t('Применить', 'Apply')
  const allVisible = !!visible.length && visible.every((topic) => selected.has(topic.id))
  function toggleAll() {
    setSelected(allVisible ? new Set() : new Set(visible.map((topic) => topic.id)))
    anchor.current = null
  }
  function range(index: number, start: number, checked: boolean, initial = selected) {
    const next = new Set(initial)
    for (let n = Math.min(start, index); n <= Math.max(start, index); n++) {
      if (checked) next.add(visible[n].id)
      else next.delete(visible[n].id)
    }
    setSelected(next)
  }
  async function apply(reject: boolean) {
    setBusy(true)
    setError('')
    try {
      await window.resona.invoke({
        op: 'reviewObjects',
        id: entry.id,
        revision: entry.updatedAt,
        accepted: reject ? [] : [...selected],
        rejected: reject ? [...selected] : [],
      })
      setSelected(new Set())
      setRejecting(false)
      anchor.current = null
    } catch (error) {
      setError(String(error).replace(/^Error: /, ''))
    } finally {
      setBusy(false)
    }
  }
  return (
    <section className="suggestions" aria-label={t('Предложения ИИ', 'AI suggestions')}>
      <h3>
        {t('Предложения ИИ', 'AI suggestions')} · {topics.length}
      </h3>
      <div className="suggestions-tools">
        <Select
          aria-label={t('Тип предложения', 'Suggestion type')}
          value={currentFilter}
          disabled={busy || rejecting}
          onChange={(event) => {
            setFilter(event.target.value)
            setSelected(new Set())
            anchor.current = null
            drag.current = null
          }}
        >
          <option value="all">
            {t('Все типы', 'All types')} ({topics.length})
          </option>
          {types.map(([key, name]) => (
            <option key={key} value={key}>
              {name} ({topics.filter((topic) => topicTypeKey(topic) === key).length})
            </option>
          ))}
        </Select>
        <button
          className="secondary"
          disabled={busy || rejecting || !visible.length}
          onClick={toggleAll}
        >
          {allVisible ? t('Снять выбор', 'Clear selection') : t('Выбрать все', 'Select all')}
        </button>
        <span aria-live="polite">
          {selected.size} / {topics.length}
        </span>
      </div>
      <div
        ref={list}
        className="suggestions-list"
        role="group"
        aria-label={t('Предложения. Проведите мышью для выбора.', 'Suggestions. Drag to select.')}
        onPointerMove={(event) => {
          if (!drag.current || !list.current) return
          const page = list.current.closest<HTMLElement>('.scroll')
          if (page) {
            const bounds = page.getBoundingClientRect()
            if (event.clientY < bounds.top + 32) page.scrollTop -= 18
            else if (event.clientY > bounds.bottom - 32) page.scrollTop += 18
          }
          const rows = [...list.current.querySelectorAll<HTMLButtonElement>('[data-index]')]
          const row = rows.find((row) => {
            const rect = row.getBoundingClientRect()
            return event.clientY >= rect.top && event.clientY <= rect.bottom
          })
          if (row)
            range(
              Number(row.dataset.index),
              drag.current.start,
              drag.current.checked,
              drag.current.initial,
            )
        }}
        onPointerUp={() => {
          drag.current = null
        }}
        onPointerCancel={() => {
          drag.current = null
        }}
        onLostPointerCapture={() => {
          drag.current = null
        }}
      >
        {visible.map((topic, index) => (
          <button
            key={topic.id}
            data-index={index}
            role="checkbox"
            aria-checked={selected.has(topic.id)}
            className="suggestion-row"
            disabled={busy || rejecting}
            onPointerDown={(event) => {
              pointer.current = event.pointerType
              if (event.button !== 0 || event.pointerType !== 'mouse') return
              event.preventDefault()
              event.currentTarget.focus({ preventScroll: true })
              list.current?.setPointerCapture(event.pointerId)
              const start = event.shiftKey && anchor.current !== null ? anchor.current : index
              const checked = !selected.has(topic.id)
              drag.current = { start, checked, initial: new Set(selected) }
              range(index, start, checked)
              anchor.current = index
            }}
            onClick={(event) => {
              if (event.detail !== 0 && pointer.current === 'mouse') return
              range(
                index,
                event.shiftKey && anchor.current !== null ? anchor.current : index,
                !selected.has(topic.id),
              )
              anchor.current = index
            }}
          >
            <span className="suggestion-check" aria-hidden>
              {selected.has(topic.id) && <Check size={14} />}
            </span>
            <span className="suggestion-content">
              <strong>
                {topic.title}
                <span>
                  {topic.existingId && t('Связать · ', 'Link · ')}
                  {topic.customType ?? topicName(topic.type)}
                </span>
              </strong>
              {topic.description && <span>{topic.description}</span>}
              {topic.evidence?.[0] && <q>{topic.evidence[0].quote}</q>}
              {topic.noteQuote && (
                <span>
                  {t('Из заметок', 'From notes')} · <q>{topic.noteQuote}</q>
                </span>
              )}
            </span>
          </button>
        ))}
        {!visible.length && <p>{t('Нет предложений для проверки', 'No suggestions to review')}</p>}
      </div>
      {error && (
        <p role="alert" className="suggestions-error">
          {error}
        </p>
      )}
      {unsaved && (
        <p className="suggestions-hint">
          {t('Сначала сохраните или отмените изменения записи.', 'Save or discard your edits first.')}
        </p>
      )}
      {selected.size > 0 && actionHost
        ? createPortal(
            <footer
              className="suggestions-actions"
              aria-label={t('Действия с предложениями', 'Suggestion actions')}
            >
              <span
                className="suggestions-selection-count"
                role="status"
                aria-label={t(`Выбрано: ${selected.size}`, `Selected: ${selected.size}`)}
              >
                {selected.size}
              </span>
              {rejecting && (
                <>
                  <span className="suggestions-hint">
                    {t('Отклонить выбранные предложения?', 'Reject selected suggestions?')}
                  </span>
                  <button className="secondary" disabled={busy} onClick={() => setRejecting(false)}>
                    {t('Отмена', 'Cancel')}
                  </button>
                </>
              )}
              <button
                className={rejecting ? 'primary danger' : 'secondary danger'}
                disabled={busy || !selected.size}
                onClick={() => (rejecting ? void apply(true) : setRejecting(true))}
              >
                {t('Отклонить', 'Reject')}
              </button>
              {!rejecting && (
                <button
                  className="primary"
                  disabled={busy || !selected.size}
                  onClick={() => void apply(false)}
                >
                  {posting ? t('Сохранение…', 'Saving…') : confirmLabel}
                </button>
              )}
            </footer>,
            actionHost,
          )
        : null}
    </section>
  )
}
