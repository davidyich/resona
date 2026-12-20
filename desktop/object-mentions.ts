import { unified } from 'unified'
import remarkParse from 'remark-parse'
import type { RootContent, Definition } from 'mdast'

const parser = unified().use(remarkParse)
type Mention = { id: string; from: number; to: number; label: string }
const cache = new Map<string, Mention[]>()

function mentions(text: string): Mention[] {
  if (!text.includes('#resona-object-')) return []
  const cached = cache.get(text)
  if (cached) return cached
  const tree = parser.parse(text)
  const definitions = new Map<string, Definition>()
  function collect(node: RootContent) {
    if (node.type === 'definition') definitions.set(node.identifier.toUpperCase(), node)
    if ('children' in node) node.children.forEach(collect)
  }
  tree.children.forEach(collect)
  const result: Mention[] = []
  function visit(node: RootContent) {
    const url =
      node.type === 'link'
        ? node.url
        : node.type === 'linkReference'
          ? definitions.get(node.identifier.toUpperCase())?.url
          : undefined
    if (url?.startsWith('#resona-object-') && node.position && 'children' in node) {
      const first = node.children[0]?.position?.start.offset
      const last = node.children.at(-1)?.position?.end.offset
      if (first !== undefined && last !== undefined)
        result.push({
          id: url.slice('#resona-object-'.length),
          from: node.position.start.offset!,
          to: node.position.end.offset!,
          label: text.slice(first, last).replace(/^@/, ''),
        })
      return
    }
    if ('children' in node) node.children.forEach(visit)
  }
  tree.children.forEach(visit)
  // Avoid retaining whole recording notes when cleaning up a deleted object.
  if (text.length <= 4096) {
    if (cache.size >= 512) cache.delete(cache.keys().next().value!)
    cache.set(text, result)
  }
  return result
}

export function objectMentionIds(text: string): string[] {
  return [...new Set(mentions(text).map(({ id }) => id))]
}

// Keep the author's label and formatting when a relation is explicitly removed.
export function unlinkObjectMentions(text: string, ids: ReadonlySet<string>): string {
  for (const mention of [...mentions(text)].reverse()) {
    if (ids.has(mention.id)) text = text.slice(0, mention.from) + mention.label + text.slice(mention.to)
  }
  return text
}
