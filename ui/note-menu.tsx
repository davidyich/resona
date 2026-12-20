import { useLayoutEffect, useRef, useState } from 'react'
import { type Command } from 'prosemirror-state'
import { addColumnAfter, addRowAfter, deleteColumn, deleteRow, deleteTable } from 'prosemirror-tables'
import type { EditorView } from 'prosemirror-view'
import {
  Bold,
  ArrowUpToLine,
  ArrowDownToLine,
  Copy,
  Code,
  Columns3,
  Heading1,
  Heading2,
  Heading3,
  Italic,
  List,
  ListChecks,
  ListOrdered,
  Pilcrow,
  Quote,
  Rows3,
  Table2,
  TableColumnsSplit,
  TableRowsSplit,
  Trash2,
  type LucideIcon,
} from 'lucide-react'
import type { ReferenceEntry } from '../desktop/domain'
import { t } from '../desktop/i18n'
import {
  insertAdjacentNoteBlock,
  insertNoteBlock,
  noteFormats,
  type NoteBlock,
} from './markdown-editing'
import { NoteReferenceMenu } from './note-reference-menu'
import { changeNoteBlock, type BlockAction } from './note-block-actions'

type Anchor = { readonly x: number; readonly y: number; readonly bottom: number }
export type Menu = Anchor &
  (
    | { readonly kind: 'format' | 'table' }
    | { readonly kind: 'block'; readonly pos: number }
    | { readonly kind: 'insert'; readonly pos: number }
    | {
        readonly kind: 'blocks' | 'link'
        readonly query: string
        readonly from: number
        readonly to: number
      }
  )

type Row = {
  readonly id: string
  readonly label: string
  readonly icon: LucideIcon
  readonly detail?: string
  readonly run: () => void
}

const blocks: readonly [NoteBlock, LucideIcon, string, string, string][] = [
  ['paragraph', Pilcrow, 'Текст', 'Paragraph', 'paragraph text абзац текст'],
  ['heading', Heading2, 'Заголовок', 'Heading', 'heading заголовок'],
  ['bullet_list', List, 'Список', 'Bullet list', 'bullet list список'],
  [
    'ordered_list',
    ListOrdered,
    'Нумерованный список',
    'Numbered list',
    'ordered numbered list нумерованный список',
  ],
  ['task', ListChecks, 'Список задач', 'Task list', 'task checklist задачи список'],
  ['blockquote', Quote, 'Цитата', 'Quote', 'quote blockquote цитата'],
  ['code_block', Code, 'Блок кода', 'Code block', 'code код'],
  ['table', Table2, 'Таблица', 'Table', 'table таблица'],
]

const formats = [
  [noteFormats.bold, Bold, 'Жирный', 'Bold'],
  [noteFormats.italic, Italic, 'Курсив', 'Italic'],
  [noteFormats.code, Code, 'Код', 'Code'],
  [noteFormats.paragraph, Pilcrow, 'Обычный текст', 'Paragraph'],
  [noteFormats.heading1, Heading1, 'Заголовок 1', 'Heading 1'],
  [noteFormats.heading2, Heading2, 'Заголовок 2', 'Heading 2'],
  [noteFormats.heading3, Heading3, 'Заголовок 3', 'Heading 3'],
] as const

const tableActions = [
  [addRowAfter, TableRowsSplit, 'Добавить строку ниже', 'Add row below'],
  [addColumnAfter, TableColumnsSplit, 'Добавить столбец справа', 'Add column to the right'],
  [deleteRow, Rows3, 'Удалить строку', 'Delete row'],
  [deleteColumn, Columns3, 'Удалить столбец', 'Delete column'],
  [deleteTable, Trash2, 'Удалить таблицу', 'Delete table'],
] as const

const labels = {
  format: ['Форматирование', 'Formatting'],
  table: ['Правка таблицы', 'Edit table'],
  blocks: ['Вставить блок', 'Insert block'],
  insert: ['Вставить блок', 'Insert block'],
  link: ['Связать с записью', 'Link a recording'],
  block: ['Действия с блоком', 'Block actions'],
} as const

function menuRows(menu: Menu, view: EditorView): Row[] {
  switch (menu.kind) {
    case 'link': {
      return []
    }
    case 'block': {
      const actions: readonly [BlockAction | 'above' | 'below', LucideIcon, string, string][] = [
        ['above', ArrowUpToLine, 'Вставить блок выше', 'Insert block above'],
        ['below', ArrowDownToLine, 'Вставить блок ниже', 'Insert block below'],
        ['duplicate', Copy, 'Дублировать блок', 'Duplicate block'],
        ['delete', Trash2, 'Удалить блок', 'Delete block'],
      ]
      return actions.map(([action, icon, ru, en]) => ({
        id: action,
        icon,
        label: t(ru, en),
        run: () => {
          if (action === 'duplicate' || action === 'delete') changeNoteBlock(view, menu.pos, action)
        },
      }))
    }
    case 'insert':
    case 'blocks': {
      const query = menu.kind === 'blocks' ? menu.query.trim().toLocaleLowerCase() : ''
      return blocks
        .filter(([, , , , tokens]) => tokens.includes(query))
        .map(([kind, icon, ru, en]) => ({
          id: kind,
          icon,
          label: t(ru, en),
          run: () =>
            menu.kind === 'insert'
              ? insertAdjacentNoteBlock(view, kind, menu.pos)
              : insertNoteBlock(view, kind, menu.to),
        }))
    }
    case 'format':
    case 'table': {
      const options: readonly (readonly [Command, LucideIcon, string, string])[] =
        menu.kind === 'table' ? tableActions : formats
      return options
        .filter(([command]) => command(view.state))
        .map(([command, icon, ru, en]) => ({
          id: en,
          icon,
          label: t(ru, en),
          run: () => command(view.state, view.dispatch, view),
        }))
    }
  }
}

type Props = {
  readonly menu: Menu
  readonly view: EditorView
  readonly entries: readonly ReferenceEntry[]
  readonly entryId: string
  readonly excludedTopicId?: string
  readonly dismiss: () => void
}

export function NoteMenu(props: Props) {
  return props.menu.kind === 'link' ? (
    <NoteReferenceMenu {...props} menu={props.menu} />
  ) : (
    <NoteActionsMenu {...props} />
  )
}

function NoteActionsMenu({ menu: initialMenu, view, dismiss }: Props) {
  const panel = useRef<HTMLDivElement>(null)
  const [insertion, setInsertion] = useState<number>()
  const menu: Menu =
    insertion === undefined ? initialMenu : { ...initialMenu, kind: 'insert', pos: insertion }
  const [selected, setSelected] = useState(0)
  const rows = menuRows(menu, view)
  const toolbar = menu.kind === 'format' || menu.kind === 'table'
  const active = Math.min(selected, rows.length - 1)

  function run(row: Row) {
    if (!view.editable) return
    if (menu.kind === 'block' && (row.id === 'above' || row.id === 'below')) {
      const block = view.state.doc.nodeAt(menu.pos)
      if (!block) return
      setInsertion(menu.pos + (row.id === 'below' ? block.nodeSize : 0))
      setSelected(0)
      return
    }
    if (!toolbar) dismiss()
    row.run()
    view.focus()
  }

  useLayoutEffect(() => {
    const popup = panel.current
    if (!popup) return
    if (!popup.matches(':popover-open')) popup.showPopover()
    const { width, height } = popup.getBoundingClientRect()
    const x = menu.kind === 'table' || menu.kind === 'block' ? menu.x - width - 6 : menu.x
    popup.style.left = Math.max(8, Math.min(x, innerWidth - width - 8)) + 'px'
    const above = menu.y - height - 6
    popup.style.top =
      (above >= 8 && (toolbar || menu.bottom + height + 6 > innerHeight)
        ? above
        : Math.max(8, Math.min(menu.bottom + 6, innerHeight - height - 8))) + 'px'
    const item = popup.querySelector('[data-active]')
    const list = popup.firstElementChild
    if (!item || !list) return
    const rect = item.getBoundingClientRect()
    const viewport = list.getBoundingClientRect()
    if (rect.top < viewport.top) list.scrollTop += rect.top - viewport.top
    if (rect.bottom > viewport.bottom) list.scrollTop += rect.bottom - viewport.bottom
  }, [menu, active, toolbar])

  function handleKey(event: KeyboardEvent, inPopup: boolean) {
    if (event.isComposing) return
    if (event.key === 'Escape') {
      dismiss()
      view.focus()
    } else if (event.key === 'F2' && rows.length) {
      panel.current?.querySelector('button')?.focus()
    } else if (!toolbar && rows.length && ['ArrowDown', 'ArrowUp'].includes(event.key)) {
      const buttons = Array.from(panel.current?.querySelectorAll('button') ?? [])
      const index = inPopup ? buttons.indexOf(document.activeElement as HTMLButtonElement) : active
      const next = (index + (event.key === 'ArrowDown' ? 1 : rows.length - 1)) % rows.length
      setSelected(next)
      if (inPopup) buttons[next]?.focus()
    } else if (!inPopup && !toolbar && active >= 0 && event.key === 'Enter') {
      run(rows[active])
    } else return
    event.preventDefault()
    event.stopPropagation()
  }

  useLayoutEffect(() => {
    const listener = (event: KeyboardEvent) => handleKey(event, false)
    view.dom.addEventListener('keydown', listener, true)
    return () => view.dom.removeEventListener('keydown', listener, true)
  })

  return (
    <div
      ref={panel}
      popover="manual"
      className="note-context"
      data-kind={menu.kind}
      role={menu.kind === 'block' ? 'menu' : 'group'}
      aria-label={t(labels[menu.kind][0], labels[menu.kind][1])}
      onKeyDown={(event) => {
        handleKey(event.nativeEvent, true)
        if (event.nativeEvent.defaultPrevented) event.stopPropagation()
      }}
    >
      <div className="note-context-items">
        {rows.map((row, index) => {
          const { id, label, icon: Icon, detail } = row
          return (
            <button
              key={id}
              type="button"
              role={menu.kind === 'block' ? 'menuitem' : undefined}
              className={toolbar ? 'icon' : undefined}
              aria-label={detail ? label + ' · ' + detail : label}
              data-hint={toolbar ? label : undefined}
              data-active={(!toolbar && index === active) || undefined}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => run(row)}
            >
              <Icon size={15} aria-hidden />
              {!toolbar && (
                <span>
                  {label}
                  {detail && <small>{detail}</small>}
                </span>
              )}
            </button>
          )
        })}
        {!rows.length && (
          <span className="note-context-empty">{t('Ничего не найдено', 'No results')}</span>
        )}
      </div>
    </div>
  )
}
