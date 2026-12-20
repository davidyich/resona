import { baseKeymap, chainCommands, setBlockType, toggleMark } from 'prosemirror-commands'
import { closeHistory, history, redo, undo } from 'prosemirror-history'
import {
  inputRules,
  textblockTypeInputRule,
  undoInputRule,
  wrappingInputRule,
} from 'prosemirror-inputrules'
import { keymap } from 'prosemirror-keymap'
import { Fragment, Slice, type Node } from 'prosemirror-model'
import { liftListItem, sinkListItem, splitListItem } from 'prosemirror-schema-list'
import { EditorState, Plugin, Selection, TextSelection, type Command } from 'prosemirror-state'
import { TableView, goToNextCell, isInTable, tableEditing } from 'prosemirror-tables'
import { Decoration, DecorationSet, type EditorView } from 'prosemirror-view'
import { t } from '../desktop/i18n'
import { noteSchema as schema } from './note-schema'

const n = schema.nodes
const mark = schema.marks

export type NoteBlock =
  | 'paragraph'
  | 'heading'
  | 'bullet_list'
  | 'ordered_list'
  | 'task'
  | 'blockquote'
  | 'code_block'
  | 'table'

function newBlock(kind: NoteBlock, content: Fragment) {
  const paragraph = n.paragraph.create(null, content)
  switch (kind) {
    case 'paragraph':
      return paragraph
    case 'heading':
      return n.heading.create({ level: 2 }, content)
    case 'blockquote':
      return n.blockquote.create(null, paragraph)
    case 'code_block':
      return n.code_block.create()
    case 'ordered_list':
    case 'bullet_list':
    case 'task':
      return n[kind === 'task' ? 'bullet_list' : kind].create(
        null,
        n.list_item.create({ checked: kind === 'task' ? false : null }, paragraph),
      )
    case 'table':
      return n.table.create(null, [
        n.table_row.create(null, [
          n.table_header.create(null, paragraph),
          n.table_header.create(null, n.paragraph.create()),
        ]),
        n.table_row.create(null, [
          n.table_cell.create(null, n.paragraph.create()),
          n.table_cell.create(null, n.paragraph.create()),
        ]),
      ])
  }
}

export function insertNoteBlock(view: EditorView, kind: NoteBlock, to: number) {
  const { state } = view
  const head = state.doc.resolve(to)
  const content = head.parent.content.cut(head.parentOffset)
  const start = head.before()
  const block = newBlock(kind, content)
  const replacement =
    kind === 'code_block' && content.size ? [block, n.paragraph.create(null, content)] : block
  const tr = closeHistory(state.tr).replaceWith(start, head.after(), replacement)
  view.dispatch(tr.setSelection(Selection.near(tr.doc.resolve(start + 1))).scrollIntoView())
}

export function insertAdjacentNoteBlock(view: EditorView, kind: NoteBlock, position: number) {
  if (!view.editable) return
  const tr = closeHistory(view.state.tr).insert(position, newBlock(kind, Fragment.empty))
  view.dispatch(tr.setSelection(Selection.near(tr.doc.resolve(position + 1))).scrollIntoView())
}

export function linkRecording(
  view: EditorView,
  {
    from,
    to,
    id,
    title,
    href,
  }: {
    readonly from: number
    readonly to: number
    readonly id: string
    readonly title: string
    readonly href?: string
  },
) {
  const link = mark.link.create({ href: href ?? '#resona-entry-' + id })
  view.dispatch(
    closeHistory(view.state.tr)
      .replaceWith(from, to, [schema.text('@' + title.replace(/\s+/gu, ' '), [link]), schema.text(' ')])
      .removeStoredMark(mark.link)
      .scrollIntoView(),
  )
}

export const noteFormats = {
  bold: toggleMark(mark.strong),
  italic: toggleMark(mark.em),
  code: toggleMark(mark.code, null, { enterInlineAtoms: false }),
  paragraph: setBlockType(n.paragraph),
  heading1: setBlockType(n.heading, { level: 1 }),
  heading2: setBlockType(n.heading, { level: 2 }),
  heading3: setBlockType(n.heading, { level: 3 }),
}

function moveBlock(view: EditorView, from: number, to: number) {
  const { state } = view
  if (!view.editable || from === to || to < 0 || to >= state.doc.childCount) return false
  const children = [...state.doc.children]
  const [moved] = children.splice(from, 1)
  children.splice(to, 0, moved)
  const offset = (index: number) =>
    state.doc.children.slice(0, index).reduce((sum, node) => sum + node.nodeSize, 0)
  const start = Math.min(from, to)
  const end = Math.max(from, to) + 1
  const target = children.slice(0, to).reduce((sum, node) => sum + node.nodeSize, 0)
  const tr = closeHistory(state.tr).replaceWith(offset(start), offset(end), children.slice(start, end))
  const { anchor, head, $head, $anchor } = state.selection
  tr.setSelection(
    state.selection instanceof TextSelection && $head.index(0) === from && $anchor.index(0) === from
      ? TextSelection.create(tr.doc, anchor - offset(from) + target, head - offset(from) + target)
      : Selection.near(tr.doc.resolve(target), 1),
  )
  view.dispatch(tr.scrollIntoView())
  view.focus()
  return true
}

function blockHandle() {
  const grip = document.createElement('button')
  grip.type = 'button'
  grip.className = 'note-block-handle'
  grip.draggable = true
  grip.setAttribute('aria-label', t('Действия с блоком', 'Block actions'))
  grip.setAttribute('aria-haspopup', 'menu')
  grip.dataset.hint = t('Действия с блоком · перетащить', 'Block actions · drag to move')
  grip.innerHTML =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="15" height="15"><circle cx="9" cy="5" r="1"/><circle cx="9" cy="12" r="1"/><circle cx="9" cy="19" r="1"/><circle cx="15" cy="5" r="1"/><circle cx="15" cy="12" r="1"/><circle cx="15" cy="19" r="1"/></svg>'
  return grip
}

function taskButton(view: EditorView, getPos: () => number | undefined, checked: boolean) {
  const button = document.createElement('button')
  button.type = 'button'
  button.className = 'rd-task-box'
  button.setAttribute('role', 'checkbox')
  button.setAttribute('aria-label', t('Отметить задачу', 'Mark task'))
  button.setAttribute('aria-checked', String(checked))
  if (checked)
    button.innerHTML =
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" width="12" height="12"><path d="m20 6-11 11-5-5"/></svg>'
  button.onmousedown = (event) => event.preventDefault()
  button.onclick = () => {
    const position = getPos()
    if (!view.editable || position == null) return
    const node = view.state.doc.nodeAt(position - 2)
    if (node?.type !== n.list_item) return
    view.dispatch(view.state.tr.setNodeMarkup(position - 2, null, { ...node.attrs, checked: !checked }))
    view.focus()
  }
  return button
}

function blockControls() {
  let drag: { pos: number; doc: Node } | undefined
  return new Plugin({
    props: {
      decorations(state) {
        const widgets: Decoration[] = []
        state.doc.forEach((node, pos) => {
          if (node.type !== n.paragraph || node.content.size)
            widgets.push(Decoration.widget(pos, blockHandle, { side: -1 }))
        })
        state.doc.descendants((node, pos) => {
          const checked = node.attrs.checked
          if (node.type === n.list_item && typeof checked === 'boolean')
            widgets.push(
              Decoration.widget(pos + 2, (view, getPos) => taskButton(view, getPos, checked), {
                key: 'task-' + checked,
                stopEvent: () => true,
              }),
            )
        })
        return DecorationSet.create(state.doc, widgets)
      },
      handleDOMEvents: {
        click(view, event) {
          const grip =
            event.target instanceof Element ? event.target.closest('.note-block-handle') : null
          if (!grip || !view.editable) return false
          event.preventDefault()
          const rect = grip.getBoundingClientRect()
          view.dom.dispatchEvent(
            new CustomEvent('note-block-menu', {
              detail: { pos: view.posAtDOM(grip, 0), x: rect.left, y: rect.top, bottom: rect.bottom },
            }),
          )
          return true
        },
        mousedown(_view, event) {
          // Let Chromium start the native drag instead of selecting editor text.
          return event.target instanceof Element && !!event.target.closest('.note-block-handle')
        },
        dragstart(view, event) {
          if (!view.editable || !(event.target instanceof Element) || !event.dataTransfer) return false
          const grip = event.target.closest('.note-block-handle')
          if (!grip) return false
          drag = { pos: view.posAtDOM(grip, 0), doc: view.state.doc }
          event.dataTransfer.setData('application/x-resona-note-block', '')
          event.dataTransfer.effectAllowed = 'move'
          return true
        },
        dragover(view, event) {
          if (drag?.doc !== view.state.doc || !event.dataTransfer) return false
          event.preventDefault()
          event.dataTransfer.dropEffect = 'move'
          return true
        },
        drop(view, event) {
          if (!drag) return false
          const source = drag
          drag = undefined
          event.preventDefault()
          if (source.doc !== view.state.doc) return true
          let target = view.state.doc.childCount - 1
          view.state.doc.forEach((_node, pos, index) => {
            const dom = view.nodeDOM(pos)
            if (dom instanceof Element && event.clientY <= dom.getBoundingClientRect().bottom)
              target = Math.min(target, index)
          })
          moveBlock(view, view.state.doc.resolve(source.pos).index(0), target)
          return true
        },
        dragend() {
          drag = undefined
          return false
        },
      },
    },
  })
}

const lineBreak: Command = (state, dispatch) => {
  if (isInTable(state)) return true
  if (state.selection.$head.parent.type.spec.code) return false
  if (!state.selection.$head.parent.isTextblock) return false
  dispatch?.(state.tr.replaceSelectionWith(n.hard_break.create()).scrollIntoView())
  return true
}

const splitNoteListItem: Command = (state, dispatch) => {
  const { $from } = state.selection
  const item = $from.depth >= 2 ? $from.node(-1) : null
  const checked = typeof item?.attrs.checked === 'boolean' ? false : null
  return splitListItem(n.list_item, { checked })(state, dispatch)
}

function normalizeTableCells() {
  return new Plugin({
    appendTransaction(transactions, _, state) {
      if (!transactions.some((tr) => tr.docChanged)) return null
      const tr = state.tr
      state.doc.descendants((table, tablePos) => {
        if (table.type !== n.table) return
        table.forEach((row, rowPos, index) => {
          row.forEach((cell, cellPos, column) => {
            const type = index === 0 ? n.table_header : n.table_cell
            const align = table.firstChild?.maybeChild(column)?.attrs.align ?? null
            if (cell.type !== type || cell.attrs.align !== align)
              tr.setNodeMarkup(tablePos + rowPos + cellPos + 2, type, { ...cell.attrs, align })
          })
        })
        return false
      })
      return tr.docChanged ? tr : null
    },
  })
}

export function noteEditorState(doc: Node) {
  return EditorState.create({
    doc,
    plugins: [
      history(),
      inputRules({
        rules: [
          textblockTypeInputRule(/^(#{1,6}) $/, n.heading, (match) => ({ level: match[1].length })),
          textblockTypeInputRule(/^```$/, n.code_block),
          wrappingInputRule(/^> $/, n.blockquote),
          wrappingInputRule(/^[-+*] $/, n.bullet_list),
          wrappingInputRule(/^(\d+)\. $/, n.ordered_list, (match) => ({ order: Number(match[1]) })),
        ],
      }),
      blockControls(),
      keymap({
        'Mod-b': noteFormats.bold,
        'Mod-i': noteFormats.italic,
        'Mod-z': undo,
        'Mod-Shift-z': redo,
        'Mod-y': redo,
        'Alt-ArrowUp': (state, _, view) =>
          !!view && moveBlock(view, state.selection.$head.index(0), state.selection.$head.index(0) - 1),
        'Alt-ArrowDown': (state, _, view) =>
          !!view && moveBlock(view, state.selection.$head.index(0), state.selection.$head.index(0) + 1),
        Backspace: undoInputRule,
        Enter: chainCommands((state) => isInTable(state), splitNoteListItem),
        'Shift-Enter': lineBreak,
        Tab: chainCommands(goToNextCell(1), sinkListItem(n.list_item)),
        'Shift-Tab': chainCommands(goToNextCell(-1), liftListItem(n.list_item)),
      }),
      keymap(baseKeymap),
      tableEditing(),
      normalizeTableCells(),
    ],
  })
}

export const noteEditorViewProps = {
  nodeViews: { table: (node: Node) => new TableView(node, 96) },
  // A GFM cell is a single line. Flatten line breaks when pasting in a cell,
  // while keeping rows and columns when another table is pasted.
  transformPasted(slice: Slice, view: EditorView) {
    if (!isInTable(view.state)) return slice
    function flatten(content: Fragment): Fragment {
      return Fragment.fromArray(
        content.content.map((node) => {
          if (node.type === n.hard_break) return schema.text(' ', node.marks)
          if (node.isText && node.text?.includes('\n'))
            return schema.text(node.text.replaceAll('\n', ' '), node.marks)
          return node.isLeaf ? node : node.copy(flatten(node.content))
        }),
      )
    }
    return new Slice(flatten(slice.content), slice.openStart, slice.openEnd)
  },
}
