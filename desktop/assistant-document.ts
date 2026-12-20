import { entry, type Settings } from './domain'
import { t } from './i18n'
import type { Vault } from './vault'

export type AssistantDocument = {
  readonly name: string
  readonly title: string
  readonly content: string
}
export function assistantDocument(value: unknown): AssistantDocument | undefined {
  if (!value || typeof value !== 'object' || !('name' in value) || !('content' in value)) return
  if (typeof value.name !== 'string' || typeof value.content !== 'string') return
  const name = value.name.trim()
  if (
    !/^[^\\/:*?"<>|\x00-\x1f]{1,200}\.md$/i.test(name) ||
    !value.content.trim() ||
    value.content.length > 64_000
  )
    return
  const title =
    'title' in value && typeof value.title === 'string'
      ? value.title.trim().slice(0, 240)
      : name.slice(0, -3)
  return { name, title: title || name, content: value.content }
}

export function assistantCanCreate(settings: Settings) {
  return (
    settings.assistantEnabled &&
    !!settings.keys[settings.assistantProvider]?.trim() &&
    !!settings.assistantModel.trim()
  )
}

/** Creation has a fixed vault destination and is called only after reviewing the proposal. */
export async function createAssistantDocument(vault: Vault, value: unknown) {
  const document = assistantDocument(value)
  if (!document || !assistantCanCreate(vault.prefs))
    throw Error(
      t('Проверьте документ и настройки ассистента.', 'Review the document and assistant settings.'),
    )
  const fileId = crypto.randomUUID()
  const bytes = Buffer.from(document.content, 'utf8')
  const record = vault.put(entry('note', document.title, ''))
  try {
    await vault.addAttachment(record.id, fileId, bytes)
    return vault.update(record.id, {
      status: 'ready',
      objectRecord: true,
      objects: [
        {
          id: fileId,
          type: 'file',
          title: document.title,
          at: 0,
          origin: 'manual',
          file: { id: fileId, name: document.name, mime: 'text/markdown', size: bytes.length },
        },
      ],
    })
  } catch (error) {
    // Derived Markdown/transcript refresh can fail after the attachment metadata
    // was committed. Return that record rather than inviting a duplicate retry.
    const saved = vault.get(record.id)
    if (saved.status === 'ready' && saved.objects.some((object) => object.file?.id === fileId))
      return saved
    vault.discardRecording(record.id)
    throw error
  }
}
