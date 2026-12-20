import { useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Search } from 'lucide-react'
import type { EditorView } from 'prosemirror-view'
import type { ReferenceEntry } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { topicKey } from '../desktop/objects'
import { linkRecording } from './markdown-editing'
import { noteReferences, type NoteReference } from './note-references'
import { NoteReferenceIcon } from './note-reference-icon'
import type { Menu } from './note-menu'

export function NoteReferenceMenu({
  menu,
  view,
  entries,
  entryId,
  excludedTopicId,
  dismiss,
}: {
  readonly menu: Extract<Menu, { kind: 'link' | 'blocks' }>
  readonly view: EditorView
  readonly entries: readonly ReferenceEntry[]
  readonly entryId: string
  readonly excludedTopicId?: string
  readonly dismiss: () => void
}) {
  const panel = useRef<HTMLDivElement>(null)
  const input = useRef<HTMLInputElement>(null)
  const id = useId()
  const [query, setQuery] = useState(menu.query)
  const [active, setActive] = useState(0)
  const excludedIds = useMemo(() => {
    if (!excludedTopicId) return new Set<string>()
    const topics = entries.flatMap((entry) => entry.objects)
    const excluded = topics.find((topic) => topic.id === excludedTopicId)
    const key = excluded && topicKey(excluded)
    return new Set(topics.filter((topic) => topicKey(topic) === key).map((topic) => topic.id))
  }, [entries, excludedTopicId])
  const matches = noteReferences(entries, query, entryId).filter(
    (reference) => !reference.topicId || !excludedIds.has(reference.topicId),
  )
  const index = Math.min(active, Math.max(0, matches.length - 1))
  const label = t('Найти запись или объект', 'Find a recording or object')
  function choose(reference: NoteReference) {
    if (!view.editable) return
    linkRecording(view, {
      from: menu.from,
      to: menu.to,
      id: reference.entryId,
      title: reference.title,
      href: reference.href,
    })
    dismiss()
    view.focus()
  }
  useLayoutEffect(() => {
    const node = panel.current
    if (!node) return
    node.showPopover()
    input.current?.focus({ preventScroll: true })
  }, [])
  useLayoutEffect(() => {
    const node = panel.current
    if (!node) return
    const { width, height } = node.getBoundingClientRect()
    const inset = node.closest('.mini .recording-workspace') ? 18 : 8
    node.style.left = Math.max(inset, Math.min(menu.x, innerWidth - width - inset)) + 'px'
    const above = menu.y - height - 6
    node.style.top =
      (menu.bottom + height + 6 <= innerHeight - inset ? menu.bottom + 6 : Math.max(inset, above)) +
      'px'
    node.querySelector('[aria-selected=true]')?.scrollIntoView({ block: 'nearest' })
  }, [menu, index, matches.length])
  return (
    <div ref={panel} className="note-context note-reference-menu" popover="manual" data-kind="link">
      <div className="note-reference-search">
        <Search size={16} aria-hidden />
        <input
          ref={input}
          role="combobox"
          aria-label={label}
          placeholder={label}
          aria-autocomplete="list"
          aria-expanded="true"
          aria-controls={id}
          aria-activedescendant={matches.length ? id + '-' + index : undefined}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value)
            setActive(0)
          }}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing) return
            if (event.key === 'Escape') {
              dismiss()
              view.focus()
            } else if (event.key === 'ArrowDown') setActive((index + 1) % Math.max(1, matches.length))
            else if (event.key === 'ArrowUp')
              setActive((index + Math.max(1, matches.length) - 1) % Math.max(1, matches.length))
            else if (event.key === 'Enter' && matches[index]) choose(matches[index])
            else return
            event.preventDefault()
            event.stopPropagation()
          }}
        />
      </div>
      <div id={id} className="note-context-items" role="listbox" aria-label={label}>
        {matches.map((reference, position) => (
          <button
            key={reference.href}
            id={id + '-' + position}
            type="button"
            role="option"
            tabIndex={-1}
            aria-selected={position === index}
            data-active={position === index || undefined}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => choose(reference)}
          >
            <NoteReferenceIcon reference={reference} />
            <span>
              <span>{reference.title}</span>
              <small>{reference.detail}</small>
            </span>
          </button>
        ))}
        {!matches.length && (
          <span className="note-context-empty">{t('Ничего не найдено', 'No results')}</span>
        )}
      </div>
    </div>
  )
}
