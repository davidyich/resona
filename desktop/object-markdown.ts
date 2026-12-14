import { createHash, randomUUID } from 'node:crypto'
import {
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  renameSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs'
import { join } from 'node:path'
import type { Entry, Topic } from './domain'
import { topicTypeKey } from './objects'

const hash = (value: string) => createHash('sha256').update(value).digest('hex').slice(0, 16)
function slug(value: string) {
  return (
    Array.from(
      value
        .normalize('NFKC')
        .replace(/[^\p{L}\p{M}\p{N} _-]+/gu, ' ')
        .trim()
        .replace(/\s+/gu, ' '),
    )
      .slice(0, 38)
      .join('')
      .trim() || 'Object'
  )
}
function folder(topic: Topic) {
  if (topic.type !== 'custom') return topic.type
  const key = topicTypeKey(topic).slice('custom:'.length)
  return 'custom-' + slug(key) + '-' + hash(key)
}
function directory(path: string) {
  if (!existsSync(path)) mkdirSync(path, { mode: 0o700 })
  if (!lstatSync(path).isDirectory()) throw Error('Invalid Markdown directory')
}
function write(path: string, text: string) {
  const temp = path + '.' + randomUUID() + '.tmp'
  try {
    writeFileSync(temp, text, { flag: 'wx', mode: 0o600 })
    renameSync(temp, path)
  } finally {
    if (existsSync(temp)) unlinkSync(temp)
  }
}

// Only published objects enter this one-way mirror. The library entry remains authoritative.
export function updateObjectFiles(root: string, entries: Entry[]) {
  if (!existsSync(root) && !entries.some((entry) => !entry.deleted && entry.objects.length)) return
  directory(root)
  const files = new Map<string, Topic>()
  const byId = new Map<string, string>()
  for (const entry of entries) {
    if (entry.deleted || entry.status === 'recording') continue
    for (const topic of entry.objects) {
      const file =
        folder(topic) +
        '/' +
        slug(topic.title) +
        '--resona-' +
        hash(JSON.stringify([entry.id, topic.id]))
      files.set(file, topic)
      if (!entry.syncConflictOf || !byId.has(topic.id)) byId.set(topic.id, file)
    }
  }
  for (const [file, topic] of files) {
    const links = (topic.related ?? []).flatMap((id) => {
      const target = byId.get(id)
      return target ? ['[[' + target + ']]'] : []
    })
    // JSON scalars/arrays are valid YAML, including names with quotes and line breaks.
    const content = [
      '---',
      'type: ' + JSON.stringify(topic.type === 'custom' ? topic.customType : topic.type),
      'aliases: ' + JSON.stringify(topic.aliases ?? []),
      'related: ' + JSON.stringify(links),
      ...(topic.url ? ['url: ' + JSON.stringify(topic.url)] : []),
      ...(topic.file
        ? [
            'filename: ' + JSON.stringify(topic.file.name),
            'mime: ' + JSON.stringify(topic.file.mime),
            'bytes: ' + topic.file.size,
            'fileId: ' + JSON.stringify(topic.file.id),
          ]
        : []),
      '---',
      '',
      '# ' + topic.title.replace(/\s+/gu, ' ').trim(),
      '',
      topic.description ?? '',
      '',
    ].join('\n')
    directory(join(root, folder(topic)))
    const path = join(root, file + '.md')
    if (existsSync(path)) {
      if (!lstatSync(path).isFile()) throw Error('Invalid Markdown file')
      if (readFileSync(path, 'utf8') === content) continue
    }
    write(path, content)
  }
  // Restrict cleanup to generated files in known type directories, never follow links.
  for (const dir of readdirSync(root, { withFileTypes: true })) {
    if (
      !dir.isDirectory() ||
      !/^(?:person|project|term|fact|task|file|link|custom-.+-[a-f0-9]{16})$/.test(dir.name)
    )
      continue
    for (const file of readdirSync(join(root, dir.name), { withFileTypes: true })) {
      if (!file.isFile() || !/--resona-[a-f0-9]{16}\.md$/.test(file.name)) continue
      if (!files.has(dir.name + '/' + file.name.slice(0, -3)))
        unlinkSync(join(root, dir.name, file.name))
    }
  }
}
