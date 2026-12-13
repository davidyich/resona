import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { t } from '../desktop/i18n'
import type { TopicOccurrence } from '../desktop/objects'
import { removeTopic } from './topic-actions'
import './objects.css'

export function ObjectDelete({
  item,
  close,
  remove = () => removeTopic(item),
}: {
  item: TopicOccurrence
  close: () => void
  remove?: () => boolean | Promise<boolean>
}) {
  const panel = useRef<HTMLDivElement>(null)
  const [pending, setPending] = useState(false)
  const { entry, topic } = item
  const label =
    topic.type === 'task'
      ? t('Удалить задачу?', 'Delete task?')
      : t('Удалить объект?', 'Delete object?')
  const description = topic.title + (entry.objectRecord ? '' : ' · ' + entry.title)
  useEffect(() => {
    const origin = document.activeElement
    panel.current?.querySelector('button')?.focus({ preventScroll: true })
    return () => {
      if (origin instanceof HTMLElement && document.activeElement === document.body)
        origin.focus({ preventScroll: true })
    }
  }, [])
  useEffect(() => {
    if (pending) return
    function escape(event: KeyboardEvent) {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopPropagation()
      close()
    }
    function outside(event: PointerEvent) {
      if (!panel.current?.contains(event.target as Node)) close()
    }
    window.addEventListener('keydown', escape, true)
    window.addEventListener('pointerdown', outside, true)
    return () => {
      window.removeEventListener('keydown', escape, true)
      window.removeEventListener('pointerdown', outside, true)
    }
  }, [pending, close])
  const bar = (
    <div
      ref={panel}
      className="object-delete-bar"
      role="alertdialog"
      aria-label={label + ' ' + description}
    >
      <div>
        <strong>{label}</strong>
        <span data-hint={description}>{description}</span>
      </div>
      <button className="secondary" disabled={pending} onClick={close}>
        {t('Отмена', 'Cancel')}
      </button>
      <button
        className="object-confirm"
        disabled={pending}
        onClick={async () => {
          setPending(true)
          try {
            if (await remove()) close()
          } finally {
            setPending(false)
          }
        }}
      >
        {t('Удалить', 'Delete')}
      </button>
    </div>
  )
  const slot = document.getElementById('object-action-slot')
  return slot ? createPortal(bar, slot) : bar
}
