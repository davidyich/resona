import assert from 'node:assert/strict'
import { test } from 'node:test'
import { EditorState, TextSelection, type Command } from 'prosemirror-state'
import { addColumnAfter, addRowAfter, deleteColumn, deleteRow, findTable } from 'prosemirror-tables'
import { redo, undo } from 'prosemirror-history'
import { noteEditorState, noteFormats } from '../ui/markdown-editing'
import { readNoteMarkdown } from '../ui/note-markdown-source'
import { entry } from '../desktop/domain'
import { noteReferences, resolveNoteReference } from '../ui/note-references'

test('note references include recordings, summaries and unique objects, never dictations or unavailable records', () => {
  const project = {
    id: 'project',
    type: 'project' as const,
    title: 'Launch',
    aliases: ['Запуск'],
    at: 0,
  }
  const meeting = {
    ...entry('meeting', 'Planning', 'synthetic'),
    status: 'ready' as const,
    objects: [project],
  }
  const note = { ...entry('note', 'Voice memo', 'synthetic'), status: 'ready' as const }
  const summary = {
    ...note,
    id: 'summary',
    title: 'Weekly review',
    dayKey: '2026-12-18',
    digestKey: 'weekly/2026-12-18',
    objects: [project],
  }
  const records = [
    { ...note, id: 'dictation', kind: 'dictation' as const, objects: [{ ...project, id: 'secret' }] },
    { ...note, id: 'deleted', deleted: true },
    { ...note, id: 'processing', status: 'processing' as const },
    meeting,
    note,
    summary,
  ]
  const references = noteReferences(records)
  assert.deepEqual(
    references.map((item) => item.kind),
    ['meeting', 'object', 'note', 'summary'],
  )
  assert.equal(noteReferences(records, 'Запуск')[0].href, '#resona-object-project')
  assert.equal(
    noteReferences(records, '', note.id).some((item) => item.entryId === note.id),
    false,
  )
  assert.equal(resolveNoteReference(records, '#resona-object-project')?.entryId, meeting.id)
  assert.equal(resolveNoteReference(records, '#resona-entry-dictation'), undefined)
  const source =
    'See [@Launch](#resona-object-project) and [Planning](#resona-entry-' + meeting.id + ').'
  const markdown = readNoteMarkdown(source)
  assert.equal(markdown.write(markdown.doc), source)
})

test('editing one paragraph preserves surrounding Markdown and the contents of its links and atoms', () => {
  const source = [
    '\ufeff  Heading',
    '  -------',
    '',
    'First [@Тест](#resona-entry-abc) with [reference][Ref] and ![alt](image.png).',
    '',
    '| A | B |',
    '| :- | -: |',
    '| `a\\|b` | ~~é~~ |',
    '',
    '    indented code',
    '',
    '<!-- keep this comment -->',
    '',
    '[Ref]: <https://example.test/a> "Example"',
    '',
  ].join('\r\n')
  const note = readNoteMarkdown(source)
  const state = EditorState.create({ doc: note.doc })
  const paragraph = note.doc.child(1)
  assert.match(paragraph.textContent, /with reference and/u)
  const edited = state.tr.insertText('New ', note.doc.child(0).nodeSize + 1).doc
  assert.equal(note.write(note.doc), source)
  const saved = note.write(edited)
  const reopened = readNoteMarkdown(saved)
  assert.equal(reopened.doc.child(1).textContent, 'New ' + paragraph.textContent)
  assert.match(saved, /\[@Тест\]\(#resona-entry-abc\)/u)
  assert.match(saved, /\[reference\]\[Ref\]/u)
  assert.match(saved, /!\[alt\]\(image\.png\)/u)
  assert.equal(saved.split('\r\n\r\n')[0], '\ufeff  Heading\r\n  -------')
  assert.equal(saved.slice(saved.indexOf('| A')), source.slice(source.indexOf('| A')))

  const selection = TextSelection.create(
    state.doc,
    note.doc.child(0).nodeSize + 1,
    note.doc.child(0).nodeSize + paragraph.nodeSize - 1,
  )
  let formatted = state.apply(state.tr.setSelection(selection))
  assert.ok(
    noteFormats.code(formatted, (tr) => {
      formatted = formatted.apply(tr)
    }),
  )
  const codeSaved = note.write(formatted.doc)
  assert.match(codeSaved, /!\[alt\]\(image\.png\)/u)
  assert.match(codeSaved, /\[reference\]\[Ref\]/u)
})

test('table actions survive saving and reopening with cell data, alignment and undo intact', () => {
  const source = '| Item | Total |\n| :--- | ---: |\n| café | **1** |\n'
  const note = readNoteMarkdown(source)
  let state = noteEditorState(note.doc)
  function run(command: Command) {
    assert.ok(
      command(state, (tr) => {
        state = state.apply(tr)
      }),
    )
  }
  function select(text: string) {
    state.doc.descendants((node, pos) => {
      if (node.isText && node.text === text)
        state = state.apply(state.tr.setSelection(TextSelection.create(state.doc, pos)))
    })
  }
  select('café')
  run(addRowAfter)
  run(addColumnAfter)
  assert.equal(state.doc.firstChild?.lastChild?.childCount, 3)
  state = state.apply(state.tr.insertText('éclair'))
  const saved = note.write(state.doc)
  const reopened = readNoteMarkdown(saved)
  assert.deepEqual(reopened.doc.toJSON(), state.doc.toJSON())
  assert.equal(reopened.doc.firstChild?.child(1).firstChild?.textContent, 'éclaircafé')
  assert.equal(reopened.doc.firstChild?.firstChild?.lastChild?.attrs.align, 'right')
  run(undo)
  assert.equal(state.doc.firstChild?.child(1).firstChild?.textContent, 'café')
  run(redo)
  assert.equal(state.doc.firstChild?.child(1).firstChild?.textContent, 'éclaircafé')
  select('Item')
  run(deleteRow)
  const table = findTable(state.selection.$head)
  assert.equal(table?.node.firstChild?.firstChild?.type.name, 'table_header')
  select('éclaircafé')
  run(deleteColumn)
  const reduced = readNoteMarkdown(note.write(state.doc)).doc
  assert.equal(reduced.firstChild?.firstChild?.lastChild?.textContent, '1')
  assert.equal(reduced.firstChild?.firstChild?.childCount, 2)
})
