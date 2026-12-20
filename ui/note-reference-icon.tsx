import { createRoot } from 'react-dom/client'
import { icons } from './common'
import { TopicSymbol } from './topic-symbol'
import { resolveNoteReference, type NoteReference } from './note-references'
import type { ReferenceEntry } from '../desktop/domain'
import type { Mark } from 'prosemirror-model'
import type { MarkView } from 'prosemirror-view'

export function NoteReferenceIcon({ reference }: { readonly reference: NoteReference }) {
  if (reference.kind === 'object')
    return <TopicSymbol typeKey={reference.typeKey ?? 'custom'} styles={[]} size={14} />
  const Icon = icons[reference.kind]
  return <Icon size={14} aria-hidden />
}

export function noteLinkView(mark: Mark, entries: readonly ReferenceEntry[]): MarkView {
  const dom = document.createElement('span')
  const contentDOM = document.createElement('span')
  dom.className = 'note-edit-link'
  dom.dataset.noteHref = mark.attrs.href
  if (mark.attrs.title) dom.dataset.noteTitle = mark.attrs.title
  const reference = resolveNoteReference(entries, mark.attrs.href)
  if (!reference) {
    dom.append(contentDOM)
    return { dom, contentDOM }
  }
  dom.classList.add('note-reference-chip')
  dom.dataset.referenceKind = reference.kind
  const icon = document.createElement('span')
  icon.className = 'note-reference-icon'
  icon.contentEditable = 'false'
  dom.append(icon, contentDOM)
  const root = createRoot(icon)
  root.render(<NoteReferenceIcon reference={reference} />)
  return {
    dom,
    contentDOM,
    ignoreMutation: (mutation) => icon.contains(mutation.target),
    destroy: () => queueMicrotask(() => root.unmount()),
  }
}
