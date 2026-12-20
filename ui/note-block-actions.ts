import type { EditorView } from 'prosemirror-view'
import { Selection } from 'prosemirror-state'
import { closeHistory } from 'prosemirror-history'

export type BlockAction = 'duplicate' | 'delete'

export function changeNoteBlock(view: EditorView, position: number, action: BlockAction) {
  if (!view.editable) return
  const { state } = view
  const node = state.doc.nodeAt(position)
  if (!node) return
  const tr = closeHistory(state.tr)
  let target = position
  switch (action) {
    case 'duplicate':
      target = position + node.nodeSize
      tr.insert(target, node)
      break
    case 'delete':
      tr.delete(position, position + node.nodeSize)
      break
  }
  view.dispatch(
    tr
      .setSelection(Selection.near(tr.doc.resolve(Math.min(target, tr.doc.content.size))))
      .scrollIntoView(),
  )
  view.focus()
}
