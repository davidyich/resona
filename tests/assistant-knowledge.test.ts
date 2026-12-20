import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { defaults, entry, type Entry, type Settings } from '../desktop/domain'
import { ask } from '../desktop/assistant'
import { assistantContext } from '../desktop/assistant-context'
import { assistantDocument, createAssistantDocument } from '../desktop/assistant-document'
import { LibraryIndex } from '../desktop/retrieval'
import { Vault } from '../desktop/vault'

const settings: Settings = {
  ...defaults,
  showObjects: true,
  assistantEnabled: true,
  assistantProvider: 'openai',
  assistantModel: 'test-model',
  objectMode: 'review',
  keys: { openai: 'fake', polza: '', openrouter: '', deepseek: '', token: '', passphrase: '' },
}
const ready = (title: string, kind: Entry['kind'] = 'meeting'): Entry => ({
  ...entry(kind, title, ''),
  status: 'ready',
})

test('Assistant reads twenty linked meetings and nested Markdown files, without cycles or dictations', async (t) => {
  const summary = ready('Weekly report', 'note')
  const meetings = Array.from({ length: 20 }, (_, i) => ({
    ...ready('Meeting ' + i),
    notes: `Only meeting ${i} contains decision-${i}.`,
  }))
  summary.summarySources = meetings.map((item) => item.id)
  meetings[0].notes += ` [report](#resona-entry-${summary.id})`
  meetings[1].objects = [
    {
      id: 'brief',
      type: 'file',
      title: 'Linked brief',
      at: 0,
      file: { id: 'attachment', name: 'brief.md', mime: 'text/markdown', size: 200 },
    },
  ]
  const linked = { ...ready('Linked voice note', 'note'), notes: 'Nested source fact.' }
  const dictation = { ...ready('Private dictation', 'dictation'), notes: 'Excluded dictation text' }
  const unrelated = { ...ready('Unrelated meeting'), notes: 'Do not send unrelated text' }
  let payload: { sources: { title: string; excerpt: string; href: string }[] } | undefined
  t.mock.method(globalThis, 'fetch', async (_url: unknown, init?: RequestInit) => {
    payload = JSON.parse(JSON.parse(String(init?.body)).messages[1].content)
    return Response.json({
      choices: [{ message: { content: '{"answer":"## Decisions\\n\\n- Item [21]"}' } }],
    })
  })
  const reply = await ask(
    new LibraryIndex(),
    [summary, ...meetings, linked, dictation, unrelated],
    settings,
    'Explain the report',
    [],
    [{ entryId: summary.id }],
    (id, fileId) => {
      assert.equal(id, meetings[1].id)
      assert.equal(fileId, 'attachment')
      return Buffer.from(
        `# Brief\n[voice note](#resona-entry-${linked.id})\n[private](#resona-entry-${dictation.id})`,
      )
    },
  )
  assert.equal(reply.sources.length, 23)
  for (let i = 0; i < meetings.length; i++)
    assert.ok(payload!.sources.some((source) => source.excerpt.includes(`decision-${i}.`)))
  assert.ok(payload!.sources.some((source) => source.excerpt.includes('Nested source fact.')))
  assert.ok(
    payload!.sources.some(
      (source) => source.title === 'Linked brief' && source.href === '#resona-object-brief',
    ),
  )
  assert.ok(!JSON.stringify(payload).includes(dictation.notes))
  assert.ok(!JSON.stringify(payload).includes(unrelated.notes))
  assert.equal(reply.answer, '## Decisions\n\n- Item [21]')
  assert.deepEqual(reply.coverage, { truncated: false, omittedSources: 0, unreadableSources: 1 })
})

test('Context fairly bounds long linked sources and reports omitted or unreadable sources', () => {
  const summary = ready('Large report', 'note')
  const meetings = Array.from({ length: 70 }, (_, i) => ({
    ...ready('Meeting ' + i),
    notes: 'Long transcript '.repeat(4000),
  }))
  summary.summarySources = meetings.map((item) => item.id)
  const context = assistantContext(
    [summary, ...meetings],
    settings,
    [{ entryId: summary.id }],
    'report',
  )
  assert.equal(context.sources.length, 64)
  assert.ok(context.sources.reduce((size, source) => size + source.snippet.length, 0) <= 96000)
  assert.equal(context.sources.at(-1)?.id, meetings[62].id)
  assert.ok(context.sources.every((source) => source.snippet.length > 0))
  assert.deepEqual(context.coverage, { truncated: true, omittedSources: 7, unreadableSources: 0 })
  const hidden = ready('Not mentionable', 'dictation')
  assert.throws(() => assistantContext([hidden], settings, [{ entryId: hidden.id }], 'read'))
  const selectedOnly = assistantContext(
    [summary, ...meetings],
    settings,
    [{ entryId: summary.id }],
    'report',
    undefined,
    { followLinks: false },
  )
  assert.equal(selectedOnly.sources.length, 1)
  const file = ready('Broken attachment')
  file.objects = [
    {
      id: 'broken-file',
      type: 'file',
      title: 'Broken',
      at: 0,
      file: { id: 'broken', name: 'broken.md', mime: 'text/markdown', size: 20 },
    },
  ]
  const partial = assistantContext([file], settings, [{ entryId: file.id }], 'read', () => {
    throw Error('Invalid attachment size')
  })
  assert.equal(partial.sources.length, 2)
  assert.equal(partial.coverage.unreadableSources, 1)
})

test('Editing one summary follows its meetings and unsaved draft links without repeating the saved summary', async (t) => {
  const summary = ready('Weekly report', 'note')
  summary.notes = 'Obsolete saved report'
  const meetings = Array.from({ length: 20 }, (_, i) => ({
    ...ready('Meeting ' + i),
    notes: 'Evidence ' + i,
  }))
  summary.summarySources = meetings.map((item) => item.id)
  const linked = { ...ready('New draft reference', 'note'), notes: 'Unsaved link evidence' }
  const draft = `Current draft [linked](#resona-entry-${linked.id})`
  t.mock.method(globalThis, 'fetch', async (_url: unknown, init?: RequestInit) => {
    const payload = JSON.parse(JSON.parse(String(init?.body)).messages[1].content)
    assert.equal(payload.notes, draft)
    assert.equal(payload.sources.length, 21)
    for (let i = 0; i < meetings.length; i++)
      assert.ok(
        payload.sources.some((source: { excerpt: string }) => source.excerpt === 'Evidence ' + i),
      )
    assert.ok(payload.sources.some((source: { excerpt: string }) => source.excerpt === linked.notes))
    assert.doesNotMatch(JSON.stringify(payload), /Obsolete saved report/)
    return Response.json({
      choices: [{ message: { content: '{"mode":"replace","text":"Updated report"}' } }],
    })
  })
  const result = await ask(
    new LibraryIndex(),
    [summary, ...meetings, linked],
    settings,
    'Update this report',
    [],
    [{ entryId: summary.id }],
    undefined,
    { entryId: summary.id, revision: summary.updatedAt, notes: draft },
  )
  assert.equal(result.answer, 'Updated report')
  assert.equal(result.sources.length, 22)
  assert.equal(summary.notes, 'Obsolete saved report')
})

test('Assistant proposes files only for document creation requests and validates filenames and object payloads', async (t) => {
  const document = {
    name: 'Decision log.md',
    title: 'Decision log',
    content: '# Decisions\n\n- Launch',
    path: 'C:/unsafe',
  }
  t.mock.method(globalThis, 'fetch', async () =>
    Response.json({
      choices: [
        {
          message: {
            content: JSON.stringify({
              answer: 'Document ready for review.',
              document,
              proposal: { type: 'fact', title: 'Launch', id: 'untrusted', related: ['untrusted'] },
            }),
          },
        },
      ],
    }),
  )
  const result = await ask(new LibraryIndex(), [], settings, 'На основе итогов сделай MD-файл', [])
  assert.deepEqual(result.document, {
    name: document.name,
    title: document.title,
    content: document.content,
  })
  assert.equal(result.proposal?.type, 'fact')
  assert.notEqual(result.proposal?.id, 'untrusted')
  assert.equal(result.proposal?.related, undefined)
  assert.equal(
    (await ask(new LibraryIndex(), [], settings, 'Explain the document', [])).document,
    undefined,
  )
  for (const name of ['../escape.md', 'C:\\escape.md', '/tmp/escape.md', 'escape.txt', 'x\u0000.md'])
    assert.equal(assistantDocument({ ...document, name }), undefined)
  assert.equal(assistantDocument({ ...document, content: 'a'.repeat(64001) }), undefined)
})

test('Confirmed documents become readable vault attachments, survive reopen and never overwrite names', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'resona-assistant-document-'))
  t.after(() => rmSync(root, { force: true, recursive: true }))
  const keychain = {
    isAsyncEncryptionAvailable: async () => true,
    encryptStringAsync: async (value: string) => Buffer.from(value),
    decryptStringAsync: async (value: Buffer) => ({ result: value.toString(), shouldReEncrypt: false }),
  }
  const vault = await Vault.open(root, keychain)
  vault.settings({ ...vault.prefs, ...settings })
  const document = {
    name: 'Report.md',
    title: 'Report',
    content: '# Report\n\n| One | Two |\n| --- | --- |\n| 1 | 2 |',
  }
  await assert.rejects(createAssistantDocument(vault, { ...document, name: '../Report.md' }))
  assert.equal(vault.all().length, 0)
  const failedWrite = t.mock.method(vault, 'addAttachment', async () => {
    throw Error('Disk unavailable')
  })
  await assert.rejects(createAssistantDocument(vault, document), /Disk unavailable/)
  assert.equal(vault.all().length, 0)
  failedWrite.mock.restore()
  const first = await createAssistantDocument(vault, document)
  const second = await createAssistantDocument(vault, { ...document, content: '# Another report' })
  assert.notEqual(first.id, second.id)
  assert.equal(first.status, 'ready')
  assert.equal(first.objectRecord, true)
  assert.equal(first.objects[0].file?.name, document.name)
  assert.equal(vault.attachment(first.id, first.objects[0].file!.id)?.toString(), document.content)
  const reopened = await Vault.open(root, keychain)
  assert.equal(
    reopened.attachment(second.id, second.objects[0].file!.id)?.toString(),
    '# Another report',
  )
  assert.equal(reopened.all().length, 2)
  reopened.settings({ ...reopened.prefs, assistantEnabled: false })
  await assert.rejects(createAssistantDocument(reopened, document))
  assert.equal(reopened.all().length, 2)
})
