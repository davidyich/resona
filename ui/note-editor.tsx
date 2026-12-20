import { useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { CellSelection, findTable } from 'prosemirror-tables'
import { EditorView } from 'prosemirror-view'
import type { RecordingMention, ReferenceEntry } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { NoteMarkdown } from './note-markdown'
import { NoteMenu, type Menu } from './note-menu'
import { noteEditorState, noteEditorViewProps } from './markdown-editing'
import { readNoteMarkdown } from './note-markdown-source'
import { readRecordingNote, recordingNoteState } from './recording-note'
import './note-editor.css'
import { noteLinkView } from './note-reference-icon'

export { NoteMarkdown }

export type NoteEditorHandle = { focus(): void }

export function NoteEditor({
  editing,
  input,
  value,
  disabled,
  onChange,
  entryId,
  excludedTopicId,
  recordingMentions,
  entries,
  openEntry,
  openObject,
  label = t('Текст заметки', 'Note text'),
}: {
  editing: boolean
  input?: RefObject<NoteEditorHandle | null>
  value: string
  disabled: boolean
  onChange: (value: string, mentions?: RecordingMention[]) => void
  entryId: string
  excludedTopicId?: string
  entries: ReferenceEntry[]
  recordingMentions?: RecordingMention[]
  openEntry?: (id: string) => void
  openObject?: (entryId: string, topicId: string) => void
  label?: string
}) {
  const host = useRef<HTMLDivElement>(null)
  const editor = useRef<EditorView | null>(null)
  const positionMenu = useRef<() => void>(null)
  const dismissed = useRef(false)
  const live = recordingMentions !== undefined
  const current = useRef({ onChange, value, disabled, label, entries, recordingMentions })
  current.current = { onChange, value, disabled, label, entries, recordingMentions }
  const session = useRef<{
    source: ReturnType<typeof readNoteMarkdown | typeof readRecordingNote>
    value: string
    mentions?: RecordingMention[]
  }>(null)
  const [menu, setMenu] = useState<Menu>()

  useLayoutEffect(() => {
    const element = host.current
    if (!editing || !element) return
    const parent = element
    const { value, recordingMentions: mentions } = current.current
    const source = mentions ? readRecordingNote(value, mentions) : readNoteMarkdown(value)
    session.current = { source, value, mentions }
    let frame = 0

    function position() {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(() => {
        if (
          dismissed.current ||
          !view.editable ||
          !parent.parentElement?.contains(document.activeElement)
        ) {
          setMenu(undefined)
          return
        }
        const { selection } = view.state
        const { to, head, $head, empty } = selection
        const rect = view.coordsAtPos(head)
        const scroll = parent.closest('.modal, .scroll, .recording-editor')?.getBoundingClientRect()
        const bounds = parent.getBoundingClientRect()
        if (
          rect.top < Math.max(bounds.top, scroll?.top ?? 0) ||
          rect.bottom > Math.min(bounds.bottom, scroll?.bottom ?? innerHeight)
        ) {
          setMenu(undefined)
          return
        }

        const anchor = { x: rect.left, y: rect.top, bottom: rect.bottom }
        if (!empty && !(selection instanceof CellSelection)) {
          setMenu(live ? undefined : { kind: 'format', ...anchor })
          return
        }
        const prefix = $head.parent.textBetween(0, $head.parentOffset, '\n', '\ufffc')
        const block =
          !live &&
          $head.depth === 1 &&
          !$head.parent.type.spec.code &&
          prefix.match(/^\s*\/([^\s/]*)$/u)
        const link = $head.parent.type.spec.code
          ? null
          : prefix.match(/(?:^|[\s(\ufffc])@([^@\[\]()\ufffc]*)$/u)
        const match = block || link
        const start = head - (match?.[1].length ?? 0) - 1
        // An existing link still starts with @ when rendered.
        if (
          match &&
          (block || !view.state.doc.rangeHasMark(start, head, view.state.schema.marks.link))
        ) {
          setMenu({ kind: block ? 'blocks' : 'link', from: start, to, query: match[1], ...anchor })
          return
        }
        const activeTable = findTable($head)
        if (activeTable) {
          const table = view.nodeDOM(activeTable.pos)
          const tableRect = table instanceof Element ? table.getBoundingClientRect() : rect
          const top = Math.max(bounds.top, scroll?.top ?? 0, tableRect.top)
          setMenu({ kind: 'table', x: tableRect.right, y: top, bottom: top })
          return
        }
        setMenu(undefined)
      })
    }

    const view = new EditorView(parent, {
      ...noteEditorViewProps,
      markViews: { link: (mark) => noteLinkView(mark, current.current.entries) },
      state: live ? recordingNoteState(source.doc) : noteEditorState(source.doc),
      editable: () => !current.current.disabled,
      attributes: () => ({
        class: 'rd-note-markdown note-content' + (live ? ' recording-notes' : ''),
        role: 'textbox',
        'aria-multiline': 'true',
        'aria-label': current.current.label,
        'data-placeholder': current.current.label,
        ...(live ? {} : { 'aria-keyshortcuts': 'Alt+ArrowUp Alt+ArrowDown F2' }),
        'aria-readonly': String(current.current.disabled),
        tabindex: '0',
      }),
      handleDOMEvents: {
        focus: () => {
          position()
          return false
        },
      },
      dispatchTransaction(tr) {
        const next = view.state.apply(tr)
        if (next === view.state) return
        view.updateState(next)
        if (tr.docChanged || tr.selectionSet) dismissed.current = false
        const draft = session.current
        if (tr.docChanged && draft) {
          const result = draft.source.write(view.state.doc)
          if (typeof result !== 'string') {
            draft.value = result.text
            draft.mentions = result.marks
            current.current.onChange(result.text, result.marks)
          } else if (result !== draft.value) {
            draft.value = result
            current.current.onChange(result)
          }
        }
        position()
      },
    })
    editor.current = view
    const scrollMenu = (event: Event) => {
      if (event.target instanceof Element && event.target.closest('.note-context')) return
      position()
    }
    const dismissOutside = (event: PointerEvent) => {
      if (event.target instanceof Node && !parent.parentElement?.contains(event.target)) {
        dismissed.current = true
        setMenu(undefined)
      }
    }
    const blockMenu = (event: Event) => {
      if (!(event instanceof CustomEvent)) return
      cancelAnimationFrame(frame)
      dismissed.current = false
      setMenu({ kind: 'block', ...event.detail })
    }
    view.dom.addEventListener('note-block-menu', blockMenu)
    positionMenu.current = position
    if (input) input.current = { focus: () => view.focus() }
    window.addEventListener('scroll', scrollMenu, true)
    window.addEventListener('resize', position)
    window.addEventListener('pointerdown', dismissOutside)
    return () => {
      cancelAnimationFrame(frame)
      window.removeEventListener('scroll', scrollMenu, true)
      window.removeEventListener('resize', position)
      window.removeEventListener('pointerdown', dismissOutside)
      if (input) input.current = null
      editor.current = null
      session.current = null
      positionMenu.current = null
      view.dom.removeEventListener('note-block-menu', blockMenu)
      view.destroy()
      dismissed.current = false
      setMenu(undefined)
    }
  }, [editing, entryId, input, live])

  useLayoutEffect(() => {
    const view = editor.current
    if (
      !view ||
      (session.current?.value === value &&
        (session.current.mentions === recordingMentions ||
          JSON.stringify(session.current.mentions) === JSON.stringify(recordingMentions)))
    )
      return
    const source = recordingMentions
      ? readRecordingNote(value, recordingMentions)
      : readNoteMarkdown(value)
    session.current = { source, value, mentions: recordingMentions }
    view.updateState(recordingMentions ? recordingNoteState(source.doc) : noteEditorState(source.doc))
    dismissed.current = false
    positionMenu.current?.()
  }, [value, recordingMentions])

  useLayoutEffect(() => {
    editor.current?.setProps({ editable: () => !disabled })
    positionMenu.current?.()
  }, [disabled, editing, label])

  return (
    <div
      className="rd-note-editor"
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) setMenu(undefined)
      }}
    >
      {editing ? (
        <div ref={host} className="note-visual" />
      ) : (
        <NoteMarkdown value={value} openEntry={openEntry} openObject={openObject} entries={entries} />
      )}
      {editing && menu && editor.current && !disabled && (
        <NoteMenu
          key={menu.kind}
          menu={menu}
          view={editor.current}
          entries={entries}
          entryId={entryId}
          excludedTopicId={excludedTopicId}
          dismiss={() => {
            dismissed.current = true
            setMenu(undefined)
          }}
        />
      )}
    </div>
  )
}
