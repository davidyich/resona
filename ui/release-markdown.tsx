import { safeReleaseLink } from '../desktop/release-notes'
import { Fragment, type ReactNode } from 'react'

type OpenLink = (url: string) => void

function inline(text: string, openLink: OpenLink, depth = 0): ReactNode {
  if (depth > 8) return text
  const pattern =
    /\\([\\`*_[\]()])|`([^`\n]+)`|(!?)\[([^\]\n]+)\]\(([^)\n]+)\)|\*\*(.+?)\*\*|__(.+?)__|\*([^*\n]+)\*|_([^_\n]+)_/g
  const parts: ReactNode[] = []
  let end = 0
  for (const match of text.matchAll(pattern)) {
    parts.push(text.slice(end, match.index))
    const [, escaped, code, image, label, destination, bold, alternateBold, italic, alternateItalic] =
      match
    let node: ReactNode
    if (escaped) node = escaped
    else if (code) node = <code>{code}</code>
    else if (label) {
      const url = !image && safeReleaseLink(destination)
      const content = inline(label, openLink, depth + 1)
      node = url ? (
        <a
          href={url}
          rel="noopener noreferrer"
          onClick={(event) => {
            event.preventDefault()
            openLink(url)
          }}
        >
          {content}
        </a>
      ) : (
        content
      )
    } else if (bold || alternateBold)
      node = <strong>{inline(bold || alternateBold, openLink, depth + 1)}</strong>
    else node = <em>{inline(italic || alternateItalic, openLink, depth + 1)}</em>
    parts.push(<Fragment key={match.index}>{node}</Fragment>)
    end = match.index + match[0].length
  }
  parts.push(text.slice(end))
  return parts
}

// A deliberately small Markdown vocabulary covers published release notes.
// Unsupported syntax remains text; React performs all escaping.
export function ReleaseMarkdown({ text, openLink }: { text: string; openLink: OpenLink }) {
  const lines = text.replace(/\r\n?/g, '\n').split('\n')
  const blocks: ReactNode[] = []
  const listItem = (line: string) => /^\s{0,3}([-+*]|\d+[.)])\s+(.+)$/.exec(line)
  const startsBlock = (line: string) =>
    !line.trim() || /^\s{0,3}(?:#{1,6}\s|`{3,}|~{3,}|>\s?)/.test(line) || listItem(line)
  for (let index = 0; index < lines.length;) {
    const key = index
    const line = lines[index++]
    if (!line.trim()) continue
    const fence = /^\s{0,3}(`{3,}|~{3,})/.exec(line)
    if (fence) {
      const content: string[] = []
      const closing = new RegExp('^\\s{0,3}' + fence[1][0] + '{' + fence[1].length + ',}\\s*$')
      while (index < lines.length && !closing.test(lines[index])) content.push(lines[index++])
      if (index < lines.length) index++
      blocks.push(
        <pre key={key}>
          <code>{content.join('\n')}</code>
        </pre>,
      )
      continue
    }
    const heading = /^\s{0,3}#{1,6}\s+(.+?)\s*#*\s*$/.exec(line)
    if (heading) {
      blocks.push(<h3 key={key}>{inline(heading[1], openLink)}</h3>)
      continue
    }
    const item = listItem(line)
    if (item) {
      const ordered = /^\d/.test(item[1])
      const items: ReactNode[] = []
      let next: RegExpExecArray | null = item
      while (next && /^\d/.test(next[1]) === ordered) {
        let content = next[2]
        while (index < lines.length && !startsBlock(lines[index])) content += '\n' + lines[index++]
        items.push(<li key={items.length}>{inline(content, openLink)}</li>)
        next = index < lines.length ? listItem(lines[index]) : null
        if (next && /^\d/.test(next[1]) === ordered) index++
      }
      blocks.push(
        ordered ? (
          <ol key={key} start={parseInt(item[1])}>
            {items}
          </ol>
        ) : (
          <ul key={key}>{items}</ul>
        ),
      )
      continue
    }
    if (/^\s{0,3}>/.test(line)) {
      const content = [line.replace(/^\s{0,3}>\s?/, '')]
      while (index < lines.length && /^\s{0,3}>/.test(lines[index]))
        content.push(lines[index++].replace(/^\s{0,3}>\s?/, ''))
      blocks.push(<blockquote key={key}>{inline(content.join('\n'), openLink)}</blockquote>)
      continue
    }
    let content = line
    while (index < lines.length && !startsBlock(lines[index])) content += '\n' + lines[index++]
    blocks.push(<p key={key}>{inline(content, openLink)}</p>)
  }
  return <>{blocks}</>
}
