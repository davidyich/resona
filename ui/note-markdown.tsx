import { Fragment, memo } from 'react'
import Markdown from 'react-markdown'
import remarkGfm from 'remark-gfm'
import { Check } from 'lucide-react'
import type { RecordingMention, ReferenceEntry } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { validWebLink } from '../desktop/materials'
import { call } from './common'
import { resolveNoteReference, type NoteReference } from './note-references'
import { NoteReferenceIcon } from './note-reference-icon'

type Navigation = {
  openEntry?: (id: string) => void
  openObject?: (entryId: string, topicId: string) => void
}

function ReferenceLink({
  reference,
  openEntry,
  openObject,
}: Navigation & { reference: NoteReference }) {
  const content = (
    <>
      <NoteReferenceIcon reference={reference} />
      <span>{reference.title}</span>
    </>
  )
  if (!openEntry && !openObject) return <span className="note-reference-chip">{content}</span>
  return (
    <button
      className="note-entry-link note-reference-chip"
      type="button"
      onClick={() => {
        if (reference.topicId && openObject) openObject(reference.entryId, reference.topicId)
        else openEntry?.(reference.entryId)
      }}
    >
      {content}
    </button>
  )
}

export function RecordingNotePreview({
  value,
  mentions,
  entries,
  ...navigation
}: Navigation & {
  value: string
  mentions?: RecordingMention[]
  entries: ReferenceEntry[]
}) {
  let start = 0
  return (
    <p>
      {mentions?.map(({ from, to, href }) => {
        const prefix = value.slice(start, from)
        start = to
        const reference = resolveNoteReference(entries, href)
        return (
          <Fragment key={from}>
            {prefix}
            {reference ? (
              <ReferenceLink reference={reference} {...navigation} />
            ) : (
              value.slice(from, to).replace(/^@/, '')
            )}
          </Fragment>
        )
      })}
      {value.slice(start)}
    </p>
  )
}

export const NoteMarkdown = memo(function NoteMarkdown({
  value,
  openEntry,
  openObject,
  entries,
}: Navigation & {
  value: string
  entries?: ReferenceEntry[]
}) {
  return (
    <div className="rd-note-markdown">
      {value.trim() ? (
        <Markdown
          skipHtml
          remarkPlugins={[remarkGfm]}
          components={{
            a: ({ children, href }) => {
              if (validWebLink(href))
                return (
                  <a
                    href={href}
                    onClick={(event) => {
                      event.preventDefault()
                      void call({ op: 'openWebLink', url: href })
                    }}
                  >
                    {children}
                  </a>
                )
              const reference = href && entries ? resolveNoteReference(entries, href) : undefined
              if (!reference) return <span>{children}</span>
              return (
                <ReferenceLink reference={reference} openEntry={openEntry} openObject={openObject} />
              )
            },
            img: ({ alt }) => <span>{alt}</span>,
            input: ({ checked }) => (
              <span className="rd-task-box" role="checkbox" aria-disabled aria-checked={!!checked}>
                {checked && <Check size={12} />}
              </span>
            ),
            table: ({ children }) => (
              <div className="rd-note-table">
                <table>{children}</table>
              </div>
            ),
          }}
        >
          {value}
        </Markdown>
      ) : (
        <p className="rd-note-empty">{t('Заметка пока пуста', 'This note is empty')}</p>
      )}
    </div>
  )
})
