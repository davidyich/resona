import { open } from 'node:fs/promises'
import { basename, extname } from 'node:path'
import { randomUUID } from 'node:crypto'
import {
  maxRecordingFileBytes,
  maxRecordingFiles,
  maxRecordingNotes,
  type AttachmentInput,
  type Entry,
  type RecordingMention,
  type Topic,
} from './domain'
import { t } from './i18n'
import { linkObjects } from './materials'
import { validRecordingMentions } from './recording-mentions'
import type { Vault } from './vault'

const mediaTypes: Record<string, string> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
  pdf: 'application/pdf',
  txt: 'text/plain',
  md: 'text/markdown',
  csv: 'text/csv',
  json: 'application/json',
  docx: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
  xlsx: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
  pptx: 'application/vnd.openxmlformats-officedocument.presentationml.presentation',
  zip: 'application/zip',
  mp3: 'audio/mpeg',
  wav: 'audio/wav',
  mp4: 'video/mp4',
}
const invalidFile = () => Error(t('Выберите файл размером до 32 МБ.', 'Choose a file up to 32 MB.'))
async function readFileInput(input: AttachmentInput) {
  if ('bytes' in input) {
    if (!(input.bytes instanceof Uint8Array) || input.bytes.length > maxRecordingFileBytes)
      throw invalidFile()
    return {
      name: input.name,
      data: Buffer.from(input.bytes.buffer, input.bytes.byteOffset, input.bytes.byteLength),
    }
  }
  const file = await open(input.path, 'r')
  try {
    const stat = await file.stat()
    if (!stat.isFile() || stat.size > maxRecordingFileBytes) throw invalidFile()
    const bytes = Buffer.allocUnsafe(stat.size)
    let offset = 0
    while (offset < stat.size) {
      const { bytesRead } = await file.read(bytes, offset, stat.size - offset, offset)
      if (!bytesRead) throw invalidFile()
      offset += bytesRead
    }
    return { name: basename(input.path), data: bytes }
  } finally {
    await file.close()
  }
}

const pngSignature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])
export function thumbnailURL(preview?: Buffer) {
  if (!preview) return undefined
  const type = preview.subarray(0, pngSignature.length).equals(pngSignature) ? 'png' : 'jpeg'
  return `data:image/${type};base64,${preview.toString('base64')}`
}

/** One owner for drafts from both windows and for capture finalization, including hotkey stops. */
export class RecordingDetails {
  private timer?: ReturnType<typeof setTimeout>
  private patch: Partial<
    Pick<Entry, 'title' | 'titleSource' | 'recordingNotes' | 'recordingMentions'>
  > = {}
  private previews = new Map<string, string>()
  private pending = Promise.resolve()
  private closing = false
  discarded = false
  constructor(
    private vault: Vault,
    readonly id: string,
    private notify: () => void,
    private report: (error: unknown) => void,
    private thumbnail: (data: Buffer) => Buffer | undefined,
  ) {}
  private current() {
    const entry = this.vault.get(this.id)
    if (this.closing || entry.status !== 'recording' || entry.kind === 'dictation')
      throw Error(t('Запись завершена.', 'The recording has ended.'))
    return entry
  }
  view(entry: Entry): Entry {
    if (entry.status !== 'recording') return entry
    return {
      ...entry,
      ...this.patch,
      objects: entry.objects.map((o) =>
        o.file && this.previews.has(o.file.id)
          ? { ...o, file: { ...o.file, preview: this.previews.get(o.file.id) } }
          : o,
      ),
    }
  }
  edit({ title, notes, mentions }: { title?: string; notes?: string; mentions?: RecordingMention[] }) {
    const entry = this.current()
    if (typeof title === 'string') {
      const name = title.trim().replace(/\s+/gu, ' ').slice(0, 240)
      this.patch.title =
        name || (entry.kind === 'note' ? t('Голосовая заметка', 'Voice note') : t('Встреча', 'Meeting'))
      this.patch.titleSource = name ? 'manual' : 'default'
    }
    if (typeof notes === 'string') {
      this.patch.recordingNotes = notes.slice(0, maxRecordingNotes)
      this.patch.recordingMentions =
        mentions?.length && validRecordingMentions(this.patch.recordingNotes, mentions)
          ? mentions
          : undefined
    }
    // Coalesce writes during continuous typing, with a bounded delay even if
    // the field stays focused. The latest patch is visible across windows.
    this.timer ??= setTimeout(() => {
      try {
        this.flush()
      } catch (error) {
        this.report(error)
      }
    }, 350)
  }
  flush() {
    clearTimeout(this.timer)
    this.timer = undefined
    if (this.discarded || !Object.keys(this.patch).length) return
    this.vault.update(this.id, this.patch)
    // Both windows receive a fresh snapshot on show. Do not clone the full
    // transcript library for every keystroke while the editor owns focus.
    this.patch = {}
  }
  attach(inputs: AttachmentInput[], at: number) {
    this.current()
    if (!Array.isArray(inputs) || !inputs.length || inputs.length > maxRecordingFiles)
      throw invalidFile()
    const job = this.pending.then(async () => {
      if (this.discarded) return
      const count = this.vault.get(this.id).objects.filter((o) => o.file).length
      if (count + inputs.length > maxRecordingFiles)
        throw Error(
          t('К одной записи можно прикрепить до 20 файлов.', 'Attach up to 20 files per recording.'),
        )
      const added: Topic[] = []
      try {
        for (const input of inputs) {
          const { name: original, data } = await readFileInput(input)
          if (this.discarded) return
          const name = original
            .replace(/[\\/:*?"<>|\x00-\x1f]/g, '_')
            .trim()
            .slice(0, 255)
          if (!name || name === '.' || name === '..') throw invalidFile()
          const mime = mediaTypes[extname(name).slice(1).toLowerCase()] ?? 'application/octet-stream'
          const id = randomUUID()
          const preview = mime.startsWith('image/') ? this.thumbnail(data) : undefined
          await this.vault.addAttachment(this.id, id, data, preview)
          if (preview) this.previews.set(id, thumbnailURL(preview)!)
          added.push({
            id,
            type: 'file',
            at,
            title: name.slice(0, 240),
            origin: 'manual',
            file: { id, name, mime, size: data.length },
          })
          if (this.discarded) return
        }
        this.vault.update(this.id, { objects: [...this.vault.get(this.id).objects, ...added] })
      } catch (error) {
        for (const { id } of added) {
          this.vault.removeAttachment(this.id, id)
          this.previews.delete(id)
        }
        throw error
      }
      this.notify()
    })
    this.pending = job.catch(() => {})
    return job
  }
  remove(fileId: string) {
    const entry = this.current()
    if (!entry.objects.some((o) => o.file?.id === fileId)) return
    this.vault.update(this.id, { objects: entry.objects.filter((o) => o.file?.id !== fileId) })
    this.previews.delete(fileId)
    this.notify()
  }
  discard() {
    this.current()
    this.discarded = true
    this.closing = true
    clearTimeout(this.timer)
  }
  async finish() {
    this.closing = true
    clearTimeout(this.timer)
    await this.pending
    if (this.discarded) {
      this.vault.discardRecording(this.id)
      return
    }
    this.flush()
    const entry = this.vault.get(this.id)
    const links = linkObjects(entry.recordingNotes ?? '')
    if (links.length) this.vault.update(this.id, { objects: [...entry.objects, ...links] })
  }
}
