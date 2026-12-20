import type { Blockquote, ListItem, PhrasingContent, RootContent, TableCell } from 'mdast'
import { type Mark, type Node } from 'prosemirror-model'
import remarkGfm from 'remark-gfm'
import remarkParse from 'remark-parse'
import remarkStringify from 'remark-stringify'
import { unified } from 'unified'
import { noteSchema as schema } from './note-schema'

const markdown = unified().use(remarkParse).use(remarkGfm).use(remarkStringify, { fences: true })
const n = schema.nodes
const m = schema.marks

function preserved(node: RootContent, inline: boolean) {
  const label =
    node.type === 'html'
      ? 'HTML'
      : node.type === 'linkReference'
        ? parseInline(node.children)
            .map((child) => child.textContent)
            .join('')
        : 'alt' in node
          ? (node.alt ?? '')
          : 'identifier' in node
            ? '[' + (node.label ?? node.identifier) + ']'
            : node.type
  return (inline ? n.preserved_inline : n.preserved_block).create({ node, label })
}

function parseInline(nodes: readonly PhrasingContent[], marks: readonly Mark[] = []): Node[] {
  return nodes.flatMap((node): Node[] => {
    switch (node.type) {
      case 'text':
        return node.value ? [schema.text(node.value, marks)] : []
      case 'strong':
        return parseInline(node.children, m.strong.create().addToSet(marks))
      case 'emphasis':
        return parseInline(node.children, m.em.create().addToSet(marks))
      case 'delete':
        return parseInline(node.children, m.strike.create().addToSet(marks))
      case 'inlineCode':
        return [schema.text(node.value, m.code.create().addToSet(marks))]
      case 'link':
        return parseInline(
          node.children,
          m.link.create({ href: node.url, title: node.title }).addToSet(marks),
        )
      case 'break':
        return [n.hard_break.create(null, null, marks)]
      case 'image':
        return [n.image.create({ src: node.url, alt: node.alt, title: node.title }, null, marks)]
      default:
        return [preserved(node, true).mark(marks)]
    }
  })
}

function parseBlock(node: RootContent): Node {
  switch (node.type) {
    case 'paragraph':
      return n.paragraph.create(null, parseInline(node.children))
    case 'heading':
      return n.heading.create({ level: node.depth }, parseInline(node.children))
    case 'blockquote':
      return n.blockquote.create(
        null,
        node.children.length ? node.children.map(parseBlock) : n.paragraph.create(),
      )
    case 'code':
      return n.code_block.create(
        { lang: node.lang ?? null, meta: node.meta ?? null },
        node.value ? schema.text(node.value) : null,
      )
    case 'thematicBreak':
      return n.horizontal_rule.create()
    case 'list':
      return (node.ordered ? n.ordered_list : n.bullet_list).create(
        { order: node.start ?? 1, spread: !!node.spread },
        node.children.map(({ checked, spread, children }) => {
          const blocks = children.map(parseBlock)
          if (blocks[0]?.type !== n.paragraph) blocks.unshift(n.paragraph.create())
          return n.list_item.create({ checked: checked ?? null, spread: !!spread }, blocks)
        }),
      )
    case 'table': {
      const width = Math.max(...node.children.map((row) => row.children.length))
      return n.table.create(
        null,
        node.children.map((row, i) =>
          n.table_row.create(
            null,
            Array.from({ length: width }, (_, j) =>
              (i === 0 ? n.table_header : n.table_cell).create(
                { align: node.align?.[j] ?? null },
                n.paragraph.create(null, parseInline(row.children[j]?.children ?? [])),
              ),
            ),
          ),
        ),
      )
    }
    default:
      return preserved(node, false)
  }
}

function wrap(mark: Mark, children: PhrasingContent[]): PhrasingContent {
  switch (mark.type) {
    case m.strong:
      return { type: 'strong', children }
    case m.em:
      return { type: 'emphasis', children }
    case m.strike:
      return { type: 'delete', children }
    case m.link:
      return { type: 'link', url: mark.attrs.href, title: mark.attrs.title, children }
    default:
      return {
        type: 'inlineCode',
        value: children.map((child) => (child.type === 'text' ? child.value : '')).join(''),
      }
  }
}

// Keep shared marks open across differently formatted runs (including links
// containing emphasized words) instead of emitting a marker pair per text node.
function printInline(nodes: readonly Node[]): PhrasingContent[] {
  const marks = (node: Node) => (node.isText ? node.marks : m.code.removeFromSet(node.marks))
  const result: PhrasingContent[] = []
  for (let i = 0; i < nodes.length;) {
    const node = nodes[i]
    const first = marks(node)[0]
    if (first) {
      const start = i++
      while (i < nodes.length && marks(nodes[i])[0]?.eq(first)) i++
      result.push(
        wrap(
          first,
          printInline(nodes.slice(start, i).map((child) => child.mark(marks(child).slice(1)))),
        ),
      )
      continue
    }
    i++
    if (node.isText) result.push({ type: 'text', value: node.text ?? '' })
    else if (node.type === n.hard_break) result.push({ type: 'break' })
    else if (node.type === n.image)
      result.push({ type: 'image', url: node.attrs.src, alt: node.attrs.alt, title: node.attrs.title })
    else result.push(node.attrs.node)
  }
  return result
}

function printBlock(node: Node): RootContent {
  switch (node.type) {
    case n.paragraph:
      return { type: 'paragraph', children: printInline(node.children) }
    case n.heading:
      return { type: 'heading', depth: node.attrs.level, children: printInline(node.children) }
    case n.blockquote:
      return { type: 'blockquote', children: node.children.map(printBlock) as Blockquote['children'] }
    case n.code_block:
      return { type: 'code', lang: node.attrs.lang, meta: node.attrs.meta, value: node.textContent }
    case n.horizontal_rule:
      return { type: 'thematicBreak' }
    case n.bullet_list:
    case n.ordered_list:
      return {
        type: 'list',
        ordered: node.type === n.ordered_list,
        start: node.attrs.order,
        spread: node.attrs.spread,
        children: node.children.map((item): ListItem => ({
          type: 'listItem',
          checked: item.attrs.checked,
          spread: item.attrs.spread,
          children: item.children.map(printBlock) as ListItem['children'],
        })),
      }
    case n.table:
      return {
        type: 'table',
        align: node.firstChild?.children.map((cell) => cell.attrs.align),
        children: node.children.map((row) => ({
          type: 'tableRow',
          children: row.children.map((cell): TableCell => ({
            type: 'tableCell',
            children: printInline(cell.firstChild?.children ?? []),
          })),
        })),
      }
    default:
      return node.attrs.node
  }
}

export function readNoteMarkdown(value: string) {
  const bom = value.startsWith('\ufeff') ? '\ufeff' : ''
  const source = value.slice(bom.length)
  const blocks = markdown.parse(source).children.map((syntax, index) => {
    const position = syntax.position?.start
    const start = (position?.offset ?? 0) - (position?.column ?? 1) + 1
    const end = syntax.position?.end.offset ?? start
    return {
      node: parseBlock(syntax),
      index,
      start,
      end: end + (source.slice(end).match(/^[ \t]*/)?.[0].length ?? 0),
    }
  })
  const byNode = new Map(blocks.map((block) => [block.node, block]))
  const doc = schema.topNodeType.create(
    null,
    blocks.length ? blocks.map((block) => block.node) : n.paragraph.create(),
  )
  const eol = source.match(/\r\n|\n|\r/)?.[0] ?? '\n'
  const edited = new WeakMap<Node, string>()

  function print(node: Node) {
    const cached = edited.get(node)
    if (cached !== undefined) return cached
    const text = markdown
      .stringify({ type: 'root', children: [printBlock(node)] })
      .replace(/\n$/, '')
      .replaceAll('\n', eol)
    edited.set(node, text)
    return text
  }

  function write(updated: Node) {
    if (updated.eq(doc)) return value
    const chunks: string[] = []
    let previous: (typeof blocks)[number] | undefined
    let previousType: Node['type'] | undefined
    for (const [index, node] of updated.children.entries()) {
      if (node.type === n.paragraph && !node.childCount) continue
      const sameIndex = blocks[index]
      const original = byNode.get(node) ?? (sameIndex?.node.eq(node) ? sameIndex : undefined)
      if (chunks.length)
        chunks.push(
          previous && original && original.index === previous.index + 1
            ? source.slice(previous.end, original.start)
            : previousType === node.type &&
                (node.type === n.bullet_list || node.type === n.ordered_list)
              ? eol + eol + '<!-- -->' + eol + eol
              : eol + eol,
        )
      chunks.push(original ? source.slice(original.start, original.end) : print(node))
      previous = original
      previousType = node.type
    }
    if (!chunks.length) return bom
    const prefix = source.slice(0, blocks[0]?.start ?? 0)
    const suffix = blocks.length ? source.slice(blocks[blocks.length - 1].end) : ''
    return bom + prefix + chunks.join('') + suffix
  }

  return { doc, write }
}
