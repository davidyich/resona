import { baseKeymap } from 'prosemirror-commands'
import { history, redo, undo } from 'prosemirror-history'
import { keymap } from 'prosemirror-keymap'
import { Fragment, Slice, type Node } from 'prosemirror-model'
import { EditorState, Plugin, type Command } from 'prosemirror-state'
import { maxRecordingNotes, type RecordingMention } from '../desktop/domain'
import { noteSchema as schema } from './note-schema'

// A single paragraph keeps editor positions aligned with plain-text offsets.
// Only the reference marks are rich. Preserve literal Markdown and blank lines.
function inline(text: string, mentions: RecordingMention[] = []) {
  const nodes: Node[] = []
  function plain(value: string) {
    value.split(/\r\n?|\n/).forEach((line, i) => {
      if (i) nodes.push(schema.nodes.hard_break.create())
      if (line) nodes.push(schema.text(line))
    })
  }
  let pos = 0
  for (const { from, to, href } of mentions) {
    plain(text.slice(pos, from))
    nodes.push(schema.text(text.slice(from, to), [schema.marks.link.create({ href })]))
    pos = to
  }
  plain(text.slice(pos))
  return Fragment.fromArray(nodes)
}

export function readRecordingNote(value: string, mentions: RecordingMention[]) {
  const doc = schema.topNodeType.create(
    null,
    schema.nodes.paragraph.create(null, inline(value, mentions)),
  )
  return {
    doc,
    write(updated: Node) {
      let text = ''
      const marks: RecordingMention[] = []
      updated.firstChild!.forEach((node) => {
        const from = text.length
        text += node.text ?? '\n'
        const link = schema.marks.link.isInSet(node.marks)
        if (link && node.isText) marks.push({ from, to: text.length, href: link.attrs.href })
      })
      return { text, marks }
    },
  }
}

const newline: Command = (state, dispatch) => {
  dispatch?.(state.tr.replaceSelectionWith(schema.nodes.hard_break.create(), false).scrollIntoView())
  return true
}

export function recordingNoteState(doc: Node) {
  return EditorState.create({
    doc,
    plugins: [
      history(),
      keymap({
        Enter: newline,
        'Shift-Enter': newline,
        'Mod-z': undo,
        'Mod-Shift-z': redo,
        'Mod-y': redo,
      }),
      keymap(baseKeymap),
      new Plugin({
        filterTransaction: ({ doc }) =>
          doc.childCount === 1 && doc.firstChild!.content.size <= maxRecordingNotes,
        props: {
          handlePaste(view, event) {
            if (event.clipboardData?.files.length) return false
            const { from, to } = view.state.selection
            const room = maxRecordingNotes - view.state.doc.firstChild!.content.size + to - from
            const text = event.clipboardData?.getData('text/plain').slice(0, room)
            if (text)
              view.dispatch(
                view.state.tr.replaceSelection(new Slice(inline(text), 0, 0)).scrollIntoView(),
              )
            return true
          },
        },
      }),
    ],
  })
}
