import { useRef, useState } from 'react'
import { Check } from 'lucide-react'
import type { Entry } from '../desktop/domain'
import { objectLabels } from '../desktop/domain'
import { topicTypeKey } from '../desktop/objects'
import { t } from '../desktop/i18n'
import { Modal } from './common'
import { Select } from './controls'
import './suggestions.css'

export function Suggestions({ entry, close }: { entry: Entry; close: () => void }) {
  const topics = entry.suggestions ?? []
  const [selected, setSelected] = useState<Set<string>>(new Set())
  const [filter, setFilter] = useState('all')
  const anchor = useRef<number | null>(null)
  const drag = useRef<{ start: number; checked: boolean; initial: Set<string> } | null>(null)
  const list = useRef<HTMLDivElement>(null)
  const pointer = useRef('mouse')
  const [busy, setBusy] = useState(false)
  const [rejecting, setRejecting] = useState(false)
  const [error, setError] = useState('')
  const types = [
    ...new Map(
      topics.map((topic) => [topicTypeKey(topic), topic.customType ?? objectLabels[topic.type]]),
    ).entries(),
  ]
  const visible = topics.filter((topic) => filter === 'all' || topicTypeKey(topic) === filter)
  const allVisible = !!visible.length && visible.every((topic) => selected.has(topic.id))
  function range(index: number, start: number, checked: boolean, initial = selected) {
    const next = new Set(initial)
    for (let n = Math.min(start, index); n <= Math.max(start, index); n++) {
      if (checked) next.add(visible[n].id)
      else next.delete(visible[n].id)
    }
    setSelected(next)
  }
  async function apply(accepted: string[]) {
    setBusy(true)
    setError('')
    try {
      await window.resona.invoke({
        op: 'reviewObjects',
        id: entry.id,
        revision: entry.updatedAt,
        accepted,
      })
      close()
    } catch (error) {
      setError(String(error).replace(/^Error: /, ''))
      setBusy(false)
    }
  }
  return (
    <Modal title={t('Предложенные объекты', 'Suggested objects')} close={busy ? () => {} : close}>
      <div className="suggestions">
        <small>{entry.title}</small>
        <div className="suggestions-tools">
          <Select
            aria-label={t('Тип предложения', 'Suggestion type')}
            value={filter}
            disabled={busy}
            onChange={(event) => {
              setFilter(event.target.value)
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
            disabled={busy || !visible.length}
            onClick={() => {
              const next = new Set(selected)
              visible.forEach((topic) => (allVisible ? next.delete(topic.id) : next.add(topic.id)))
              setSelected(next)
            }}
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
            const bounds = list.current.getBoundingClientRect()
            if (event.clientY < bounds.top + 32) list.current.scrollTop -= 18
            else if (event.clientY > bounds.bottom - 32) list.current.scrollTop += 18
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
              disabled={busy}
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
                  <span>{topic.customType ?? objectLabels[topic.type]}</span>
                </strong>
                {topic.description && <span>{topic.description}</span>}
                {topic.evidence?.[0] && <q>{topic.evidence[0].quote}</q>}
              </span>
            </button>
          ))}
          {!visible.length && <p>{t('Нет предложений для проверки', 'No suggestions to review')}</p>}
        </div>
        <p className="suggestions-hint">
          {rejecting
            ? t(
                'Отклонить все предложения этой записи?',
                'Reject every suggestion from this recording?',
              )
            : t(
                'Принятые добавятся в объекты, остальные предложения будут удалены.',
                'Accepted items become objects. Other suggestions will be removed.',
              )}
        </p>
        {error && (
          <p role="alert" className="suggestions-error">
            {error}
          </p>
        )}
        <footer>
          <button disabled={busy} onClick={rejecting ? () => setRejecting(false) : close}>
            {t('Отмена', 'Cancel')}
          </button>
          <button
            disabled={busy || !topics.length}
            onClick={() => (rejecting ? void apply([]) : setRejecting(true))}
          >
            {rejecting ? t('Да, отклонить все', 'Yes, reject all') : t('Отклонить все', 'Reject all')}
          </button>
          {!rejecting && (
            <button
              className="primary"
              disabled={busy || !selected.size}
              onClick={() => void apply([...selected])}
            >
              {busy ? t('Сохранение…', 'Saving…') : t('Добавить', 'Add')} {selected.size || ''}
            </button>
          )}
        </footer>
      </div>
    </Modal>
  )
}
