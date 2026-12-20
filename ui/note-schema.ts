import { Schema, type MarkSpec, type NodeSpec } from 'prosemirror-model'
import { schema as basic } from 'prosemirror-schema-basic'
import { addListNodes } from 'prosemirror-schema-list'
import { tableNodes } from 'prosemirror-tables'
import { t } from '../desktop/i18n'

const link: MarkSpec = {
  ...basic.spec.marks.get('link'),
  attrs: { href: {}, title: { default: null } },
  inclusive: false,
  toDOM(mark) {
    // Recording and external links are inert while editing.
    return [
      'span',
      {
        class: 'note-edit-link',
        'data-note-href': mark.attrs.href,
        'data-note-title': mark.attrs.title,
      },
      0,
    ]
  },
  parseDOM: [
    { tag: 'a[href]', getAttrs: (node) => ({ href: node.getAttribute('href'), title: node.title }) },
    {
      tag: 'span[data-note-href]',
      getAttrs: (node) => ({ href: node.dataset.noteHref, title: node.dataset.noteTitle ?? null }),
    },
  ],
}

function preserved(inline: boolean): NodeSpec {
  return {
    attrs: { node: {}, label: {} },
    inline,
    group: inline ? 'inline' : 'block',
    atom: true,
    leafText: (node) => node.attrs.label,
    toDOM: (node) => [
      inline ? 'span' : 'div',
      { class: 'note-preserved', contenteditable: 'false' },
      node.attrs.label,
    ],
  }
}

const tables = tableNodes({
  tableGroup: 'block',
  cellContent: 'paragraph',
  cellAttributes: {
    align: {
      default: null,
      getFromDOM: (dom) => dom.style.textAlign || null,
      setDOMAttr: (value, attrs) => {
        if (value) attrs.style = 'text-align:' + value
      },
    },
  },
})

export const noteSchema = new Schema({
  nodes: addListNodes(basic.spec.nodes, 'paragraph block*', 'block')
    .update('image', {
      ...basic.spec.nodes.get('image'),
      inline: true,
      group: 'inline',
      attrs: { src: {}, alt: { default: '' }, title: { default: null } },
      toDOM: (node) => [
        'span',
        {
          class: 'note-preserved',
          'data-note-image': node.attrs.src,
          'data-note-alt': node.attrs.alt,
          'data-note-title': node.attrs.title,
        },
        node.attrs.alt || t('Изображение', 'Image'),
      ],
      parseDOM: [
        {
          tag: 'img[src]',
          getAttrs: (node) => ({
            src: node.getAttribute('src'),
            title: node.title,
            alt: node.getAttribute('alt') ?? '',
          }),
        },
        {
          tag: 'span[data-note-image]',
          getAttrs: (node) => ({
            src: node.dataset.noteImage,
            title: node.dataset.noteTitle ?? null,
            alt: node.dataset.noteAlt ?? '',
          }),
        },
      ],
    })
    .update('code_block', {
      ...basic.spec.nodes.get('code_block'),
      content: 'text*',
      group: 'block',
      marks: '',
      attrs: { lang: { default: null }, meta: { default: null } },
    })
    .update('bullet_list', {
      content: 'list_item+',
      group: 'block',
      attrs: { spread: { default: false } },
      parseDOM: [{ tag: 'ul' }],
      toDOM: () => ['ul', 0],
    })
    .update('ordered_list', {
      content: 'list_item+',
      group: 'block',
      attrs: { order: { default: 1 }, spread: { default: false } },
      parseDOM: [
        { tag: 'ol', getAttrs: (node) => ({ order: Number(node.getAttribute('start') ?? 1) }) },
      ],
      toDOM: (node) => ['ol', node.attrs.order === 1 ? {} : { start: node.attrs.order }, 0],
    })
    .update('list_item', {
      content: 'paragraph block*',
      defining: true,
      attrs: { checked: { default: null }, spread: { default: false } },
      parseDOM: [{ tag: 'li' }],
      toDOM: (node) => ['li', { 'data-task': typeof node.attrs.checked === 'boolean' || null }, 0],
    })
    .append({ ...tables, preserved_block: preserved(false), preserved_inline: preserved(true) }),
  marks: basic.spec.marks.update('link', link).append({
    strike: { toDOM: () => ['s', 0], parseDOM: [{ tag: 's' }, { tag: 'del' }, { tag: 'strike' }] },
  }),
})
