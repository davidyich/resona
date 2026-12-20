import { createHash, randomBytes, randomUUID } from 'node:crypto'
import {
  existsSync,
  mkdirSync,
  readdirSync,
  unlinkSync,
  rmSync,
  lstatSync,
  readFileSync,
} from 'node:fs'
import { LibraryStorage, uuid, filename, type Keychain } from './library-storage'
export { KeyStoreUnavailable, PasswordError } from './library-storage'
import { t } from './i18n'
import { join } from 'node:path'
import { stat } from 'node:fs/promises'
import { isDeepStrictEqual } from 'node:util'
import { previewSettings, type OriginalLibrary } from './test-workspace'
import {
  defaults,
  sections,
  validSectionOrder,
  maxRecordingNotes,
  maxRecordingFileBytes,
  maxRecordingPreviewBytes,
  type Entry,
  type Settings,
} from './domain'
import { isMarkdownFile } from './materials'
import { normalizeProviderPreferences } from './provider-settings'
import { validRecipes, remapRecipeTypes } from './recipe-config'
import { settingsAdapter } from './sync-settings'
import { recommendedDictation, recommendedMeeting, speechModelLanguage } from '../speech/types'
import {
  topicValid,
  validRecordingLinks,
  validExcludedAnalysisTypes,
  normalizeTopicText,
} from './objects'
import {
  planTopicTypeChange,
  remapAnalysisTypes,
  validTopicStyles,
  type TopicTypeChange,
  type NewTopicType,
} from './topic-types'
import { statusPatch, validTaskStatuses } from './task-status'
import { updateObjectFiles } from './object-markdown'
import { unlinkRelations, type UnlinkRelation } from './object-relations'
import { validRecordingMentions } from './recording-mentions'
import { managedTranscriptFile, readableTranscript, transcriptFilename } from './readable-transcript'
import type { SyncStore, SyncState } from '../sync'

const maxCachedDigests = 2048
function checkId(id: string) {
  if (!uuid.test(id)) throw Error('Неверный идентификатор записи')
}
function validate(e: Entry) {
  checkId(e.id)
  if (!Number.isSafeInteger(e.updatedAt)) throw Error('Повреждена дата изменения')
  if (e.deleted === true) return
  if (
    !['meeting', 'note', 'dictation'].includes(e.kind) ||
    typeof e.notes !== 'string' ||
    (e.recordingNotes !== undefined &&
      (typeof e.recordingNotes !== 'string' || e.recordingNotes.length > maxRecordingNotes)) ||
    (e.recordingMentions !== undefined &&
      !validRecordingMentions(e.recordingNotes ?? '', e.recordingMentions)) ||
    typeof e.title !== 'string' ||
    (e.description !== undefined &&
      (typeof e.description !== 'string' || e.description.length > 280)) ||
    (e.descriptionSource !== undefined && !['manual', 'ai'].includes(e.descriptionSource)) ||
    (e.titleSource !== undefined && !['default', 'manual', 'ai'].includes(e.titleSource)) ||
    !Number.isFinite(e.duration) ||
    e.duration < 0 ||
    !Number.isFinite(e.createdAt) ||
    (e.source != null && typeof e.source !== 'string') ||
    (e.message != null && typeof e.message !== 'string') ||
    !Array.isArray(e.tracks) ||
    !e.tracks.every(
      (t) =>
        filename.test(t.name) &&
        t.name.startsWith(t.channel + '-') &&
        Number.isSafeInteger(t.samples) &&
        t.samples > 0 &&
        t.samples <= 16000 * 30 &&
        Number.isFinite(t.start) &&
        t.start >= 0,
    ) ||
    !Array.isArray(e.segments) ||
    !e.segments.every(
      (s) =>
        ['system', 'mic'].includes(s.channel) &&
        typeof s.text === 'string' &&
        Number.isFinite(s.start) &&
        Number.isFinite(s.end),
    ) ||
    !Array.isArray(e.objects) ||
    !e.objects.every(topicValid) ||
    (e.objectLinks !== undefined && !validRecordingLinks(e.objectLinks)) ||
    (e.suggestions !== undefined &&
      (!Array.isArray(e.suggestions) || !e.suggestions.every(topicValid))) ||
    (e.objectRecord != null &&
      (e.objectRecord !== true ||
        e.kind !== 'note' ||
        e.objects.length !== 1 ||
        !e.objects[0].title.trim() ||
        e.tracks.length !== 0 ||
        e.segments.length !== 0)) ||
    (e.summarySources != null &&
      (!Array.isArray(e.summarySources) ||
        !e.summarySources.every((id) => typeof id === 'string' && uuid.test(id)))) ||
    (e.originalDictation != null && typeof e.originalDictation !== 'string') ||
    (e.analysisSummary != null && typeof e.analysisSummary !== 'string')
  )
    throw Error('Неверный формат записи')
}
const blank = (): Settings => ({
  ...defaults,
  keys: { openai: '', polza: '', deepseek: '', openrouter: '', token: '', passphrase: '' },
})
export class Vault {
  #originalSettings?: Settings
  readonly originalArchive?: import('./domain').Snapshot['originalArchive']
  #originalVersions = new Map<string, number>()
  #index = new Map<string, Entry>()
  #availability = new Map<string, boolean>()
  #digests = new Map<string, { mtime: number; size: number; digest: string }>()
  prefs: Settings
  markdownError = false
  passwordLinkFailed = false
  #transcriptErrors = new Set<string>()
  get transcriptError() {
    return !this.storage.encrypted && this.#transcriptErrors.size > 0
  }
  #loading = true
  #revision = 0
  get revision() {
    return this.#revision
  }
  static isNew(root: string) {
    return !existsSync(root) || readdirSync(root).length === 0
  }
  static protection = LibraryStorage.protection
  static hasRecovery = LibraryStorage.hasRecovery
  static async open(root: string, safe: Keychain, password?: string, testProfile?: string) {
    const vault = new Vault(
      testProfile
        ? await LibraryStorage.openTest(root, testProfile, safe, password)
        : await LibraryStorage.open(root, safe, password),
    )
    if (
      vault.libraryProtection !== 'plain' &&
      vault.prefs.repo &&
      vault.prefs.encrypted &&
      vault.prefs.keys.passphrase
    ) {
      // Opening old connected libraries must not depend on the next sync or a clipboard action.
      try {
        await vault.sharedPassword()
      } catch {
        vault.passwordLinkFailed = true
      }
    }
    return vault
  }
  static async preview(
    original: OriginalLibrary,
    profile: string,
    safe: Keychain,
    password?: string,
    linkPassword = false,
  ) {
    if (linkPassword && password !== undefined)
      await LibraryStorage.linkLegacyArchive(original.root, safe, password)
    const { storage, source } = await LibraryStorage.preview(
      original.root,
      profile,
      original.id,
      safe,
      password,
    )
    return new Vault(storage, source)
  }
  get libraryProtection() {
    return this.storage.protection
  }
  get archivePasswordShared() {
    const { repo, encrypted, keys } = this.prefs
    return (
      !!repo &&
      encrypted &&
      this.libraryProtection !== 'plain' &&
      keys.passphrase === this.recoveryPassword()
    )
  }
  recoveryPassword() {
    return this.storage.recoveryPassword()
  }
  async useArchivePassword(password: string) {
    await this.storage.useArchivePassword(password)
    this.passwordLinkFailed = false
  }
  async sharedPassword() {
    const { repo, encrypted, keys } = this.prefs
    if (repo && encrypted && keys.passphrase) await this.useArchivePassword(keys.passphrase)
    return this.recoveryPassword()
  }
  private archiveLibraryPassword() {
    const { repo, encrypted, keys } = this.prefs
    return repo &&
      encrypted &&
      /^[A-Za-z0-9_-]{43}$/.test(keys.passphrase) &&
      Buffer.from(keys.passphrase, 'base64url').toString('base64url') === keys.passphrase
      ? keys.passphrase
      : undefined
  }
  libraryPassword() {
    const { repo, encrypted, keys } = this.prefs
    if (repo && encrypted && keys.passphrase) return keys.passphrase
    return this.libraryProtection !== 'plain'
      ? this.storage.recoveryPassword()
      : randomBytes(32).toString('base64url')
  }
  async setEncryption(enabled: boolean, draftPassword?: string) {
    const password =
      enabled && this.libraryProtection === 'plain'
        ? this.archiveLibraryPassword() || draftPassword || randomBytes(32).toString('base64url')
        : undefined
    await this.storage.setEncryption(enabled, password)
    if (enabled) await this.sharedPassword()
    this.#digests.clear()
    if (!enabled) this.refreshTranscripts()
    if (!enabled && this.prefs.markdownObjects) this.refreshMarkdown()
  }
  get root() {
    return this.storage.root
  }
  async relocate(move: (files: string[]) => Promise<string>) {
    await this.storage.relocate(move)
    this.#availability.clear()
    this.#digests.clear()
  }
  async erase(remove: (files: string[]) => Promise<void>) {
    await this.storage.erase(remove)
  }
  private constructor(
    private storage: LibraryStorage,
    private readonly source?: LibraryStorage,
  ) {
    const ids = storage.records()
    const local = this.json('settings') ?? {}
    const { dense, style, ...saved } = source ? JSON.parse(source.read('settings').toString()) : local
    const ordered = Array.isArray(saved.sectionOrder) ? saved.sectionOrder : []
    const order = [
      ...new Set([...ordered.filter((id: string) => sections.some((s) => s === id)), ...sections]),
    ]
    const language = speechModelLanguage({ ...defaults, ...saved })
    this.prefs = {
      ...blank(),
      ...saved,
      meeting: saved.meeting ?? recommendedMeeting(language),
      dictation: saved.dictation ?? recommendedDictation(language),
      dictationInsertion: saved.dictationInsertion === 'animated' ? 'animated' : 'instant',
      // Older versions saved model IDs without distinguishing a manual choice.
      meetingChosen: saved.meetingChosen ?? !!saved.meeting,
      dictationChosen: saved.dictationChosen ?? !!saved.dictation,
      // New plain libraries keep objects readable by type. Preserve an older
      // library's explicit opt-out and never start an export during an upgrade.
      markdownObjects:
        saved.markdownObjects ??
        (!ids.length && !storage.encrypted && !existsSync(storage.path('settings'))),
      topicStyles: validTopicStyles(saved.topicStyles) ? saved.topicStyles : [],
      excludedAnalysisTypes: validExcludedAnalysisTypes(saved.excludedAnalysisTypes)
        ? saved.excludedAnalysisTypes
        : [],
      taskStatuses: validTaskStatuses(saved.taskStatuses) ? saved.taskStatuses : [],
      recipes: validRecipes(saved.recipes) ? saved.recipes : [],
      recipeRuns:
        saved.recipeRuns && typeof saved.recipeRuns === 'object' && !Array.isArray(saved.recipeRuns)
          ? Object.fromEntries(
              Object.entries(saved.recipeRuns).filter(([, value]) => typeof value === 'string'),
            )
          : {},
      sectionOrder: validSectionOrder(order) ? order : [...sections],
    }
    this.prefs = { ...this.prefs, ...normalizeProviderPreferences(this.prefs) }
    if (source) {
      this.originalArchive = {
        repo: this.prefs.repo,
        encrypted: this.prefs.encrypted,
        connected: !!(this.prefs.repo && this.prefs.keys.token),
        autoSync: this.prefs.autoSync,
      }
      this.#originalSettings = previewSettings(this.prefs)
      // Older overlays persisted a full, blank credentials map whenever
      // any one provider was edited. Only their nonempty entries are overrides.
      const legacy = local.keys && Object.hasOwn(local.keys, 'token')
      const overrides = Object.fromEntries(
        Object.entries(local.keys ?? {}).filter(
          ([, value]) => typeof value === 'string' && (!legacy || value),
        ),
      )
      this.prefs = previewSettings({
        ...this.#originalSettings,
        ...local,
        keys: { ...this.#originalSettings.keys, ...overrides },
      })
      for (const id of source.records()) {
        const record = JSON.parse(source.read(id).toString()) as Entry
        validate(record)
        if (record.id !== id) throw Error('Неверный идентификатор записи')
        // Never recover a job that may still be active in the primary app.
        if (record.deleted || ['recording', 'importing', 'processing'].includes(record.status)) continue
        this.#originalVersions.set(id, record.updatedAt)
        this.#index.set(id, record)
      }
    }
    for (const id of ids) {
      const record = JSON.parse(storage.read(id).toString()) as Entry
      if (source) {
        // A trial edit only applies to the exact original revision it came from.
        if (record.originalVersion !== this.#originalVersions.get(id)) continue
        delete record.originalVersion
      }
      validate(record)
      if (record.id !== id) throw Error('Неверный идентификатор записи')
      this.#index.set(record.id, record)
      if (!record.deleted && ['processing', 'recording', 'importing'].includes(record.status))
        this.update(record.id, {
          status: 'pending',
          message: 'Работа была прервана. Сохранены доступные фрагменты.',
        })
    }
    this.#loading = false
    if (!source) this.refreshTranscripts()
    if (this.prefs.markdownObjects && (ids.length || existsSync(this.objectsFolder)))
      this.refreshMarkdown()
  }
  get objectsFolder() {
    return join(this.root, 'Objects')
  }
  managedFiles(): string[] {
    return this.storage.managedFiles()
  }
  private refreshTranscripts(entry?: Entry) {
    if (this.storage.encrypted || this.source) return
    for (const item of entry ? [entry] : this.all()) {
      this.#transcriptErrors.delete(item.id)
      if (
        item.deleted ||
        item.objectRecord ||
        item.status === 'recording' ||
        item.status === 'importing'
      )
        continue
      try {
        this.storage.assertWritable()
        const directory = join(this.root, item.id)
        if (!existsSync(directory)) mkdirSync(directory, { mode: 0o700 })
        if (!lstatSync(directory).isDirectory()) throw Error('Invalid transcript directory')
        const key = item.id + '/' + transcriptFilename
        const path = this.storage.path(key)
        let present = false
        try {
          lstatSync(path)
          present = true
        } catch (error) {
          if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error
        }
        const text = readableTranscript(item)
        if (present) {
          if (!managedTranscriptFile(path, item.id))
            throw Error('Transcript file is not managed by Resona')
          if (readFileSync(path, 'utf8') === text) continue
        }
        this.storage.write(key, Buffer.from(text, 'utf8'))
      } catch {
        // A collision must not prevent other records from getting readable copies.
        this.#transcriptErrors.add(item.id)
      }
    }
  }
  private refreshMarkdown() {
    if (this.libraryProtection !== 'plain' || this.source) return
    try {
      updateObjectFiles(this.objectsFolder, this.prefs.markdownObjects ? this.all() : [])
      this.markdownError = false
    } catch {
      // A broken external copy must not turn a successful vault write into a failed save.
      this.markdownError = true
    }
  }
  private json(name: string) {
    return existsSync(this.storage.path(name))
      ? JSON.parse(this.storage.read(name).toString())
      : undefined
  }
  lastDigest(period: 'daily' | 'weekly') {
    return this.json('digest-' + period)?.key as string | undefined
  }
  completeDigest(period: 'daily' | 'weekly', key: string) {
    this.storage.write('digest-' + period, Buffer.from(JSON.stringify({ key })))
  }
  changeTopicType(change: TopicTypeChange, revision: number, analyzing: ReadonlySet<string>) {
    const plan = planTopicTypeChange(this.all(), this.prefs.topicStyles, change)
    if (plan.changes.length && revision !== this.revision)
      throw Error(
        t(
          'Библиотека изменилась. Выберите тип ещё раз.',
          'The library changed. Select the type again.',
        ),
      )
    for (const { before, after } of plan.changes) {
      if (analyzing.has(before.id) || ['recording', 'importing', 'processing'].includes(before.status))
        throw Error(
          t('Дождитесь окончания обработки записи.', 'Wait for the recording to finish processing.'),
        )
      validate(after)
    }
    // A type change preserves every object ID, file, relation and transcript.
    // Publish the in-memory batch and rebuild derived files only once.
    const written: Entry[] = []
    try {
      for (const { before, after } of plan.changes) {
        this.writeEntry(after)
        written.push(before)
      }
      this.settings({
        ...this.prefs,
        topicStyles: plan.styles,
        excludedAnalysisTypes: remapAnalysisTypes(this.prefs.excludedAnalysisTypes, change),
        recipes: remapRecipeTypes(this.prefs.recipes, change),
      })
    } catch (error) {
      for (const previous of written) this.writeEntry(previous)
      throw error
    }
    if (written.length) {
      for (const { after } of plan.changes) this.#index.set(after.id, after)
      this.#revision++
      if (this.prefs.markdownObjects) this.refreshMarkdown()
    }
  }
  settings(next: Settings, fromSync = false) {
    if (this.libraryProtection !== 'plain' && next.markdownObjects && !this.prefs.markdownObjects)
      throw Error(
        t(
          'Копии в Markdown доступны без шифрования.',
          'Markdown copies require an unencrypted library.',
        ),
      )
    if (this.source) next = previewSettings(next)
    const previous = this.prefs
    const removed = new Set(
      previous.taskStatuses
        .filter((status) => !next.taskStatuses.some((s) => s.id === status.id))
        .map((status) => status.id),
    )
    const base = this.#originalSettings
    const saved: Record<string, unknown> = base
      ? Object.fromEntries(
          Object.entries(next).filter(
            ([field, value]) => !isDeepStrictEqual(value, base[field as keyof Settings]),
          ),
        )
      : next
    if (base && saved.keys) {
      // A test-only override must not copy other providers' keys to disk
      // or freeze them at their old values after the original is refreshed.
      saved.keys = Object.fromEntries(
        Object.entries(next.keys).filter(
          ([id, value]) => value !== base.keys[id as keyof Settings['keys']],
        ),
      )
    }
    this.storage.write('settings', Buffer.from(JSON.stringify(saved)))
    this.prefs = next
    if (removed.size && !fromSync) {
      // Update each recording once, even when several of its tasks shared a deleted column.
      for (const e of this.all()) {
        const affected = (o: Entry['objects'][number]) =>
          o.type === 'task' && !!o.status && removed.has(o.status)
        if (e.objects.some(affected))
          this.update(e.id, {
            objects: e.objects.map((o) => (affected(o) ? { ...o, ...statusPatch('active') } : o)),
          })
      }
    }
    if (previous.markdownObjects !== next.markdownObjects || this.markdownError) this.refreshMarkdown()
  }
  get(id: string) {
    const e = this.#index.get(id)
    if (!e || e.deleted) throw Error('Запись удалена')
    return e
  }
  all() {
    return Array.from(this.#index.values())
      .filter((e) => !e.deleted)
      .sort((a, b) => b.createdAt - a.createdAt)
  }
  private writeEntry(e: Entry) {
    const originalVersion = this.#originalVersions.get(e.id)
    this.storage.write(
      e.id,
      Buffer.from(JSON.stringify(originalVersion === undefined ? e : { ...e, originalVersion })),
    )
  }
  put(e: Entry, newTypes: NewTopicType[] = []) {
    validate(e)
    const old = this.#index.get(e.id)
    const previous = this.prefs
    if (newTypes.length) {
      const entries = this.all()
      let styles = previous.topicStyles
      for (const { name, description } of newTypes) {
        if (
          !e.objects.some(
            (o) =>
              o.type === 'custom' &&
              o.customType &&
              normalizeTopicText(o.customType) === normalizeTopicText(name),
          )
        )
          throw Error(t('Проверьте тип объекта.', 'Check the object type.'))
        styles = planTopicTypeChange(entries, styles, {
          kind: 'save',
          name,
          description,
          icon: 'Shapes',
          color: 'accent',
        }).styles
      }
      this.settings({ ...previous, topicStyles: styles })
    }
    try {
      this.writeEntry(e)
    } catch (error) {
      if (newTypes.length) this.settings(previous)
      throw error
    }
    this.#index.set(e.id, e)
    this.#revision++
    this.#availability.delete(e.id)
    if (e.deleted) this.storage.removeRecording(e.id)
    else if (old && old.objects !== e.objects) {
      for (const { file } of old.objects ?? []) {
        if (file && !e.objects.some((o) => o.file?.id === file.id)) this.removeAttachment(e.id, file.id)
      }
    }
    if (
      !this.#loading &&
      this.prefs.markdownObjects &&
      (old?.objects?.length || e.objects?.length) &&
      e.status !== 'recording' &&
      (old?.objects !== e.objects || old?.status === 'recording')
    )
      this.refreshMarkdown()
    if (!this.#loading) this.refreshTranscripts(e)
    return e
  }
  unlinkRelations(
    pairs: UnlinkRelation[],
    analyzing: ReadonlySet<string>,
    edit?:
      | { id: string; remove: true }
      | {
          id: string
          patch: Partial<Entry>
          newTypes?: NewTopicType[]
        },
  ) {
    if (
      !Array.isArray(pairs) ||
      pairs.length > 128 ||
      pairs.some(
        (pair) => !pair || typeof pair.sourceId !== 'string' || typeof pair.targetId !== 'string',
      )
    )
      throw Error(t('Проверьте связи объектов.', 'Check object relations.'))
    const entries = this.all()
    const old = edit ? this.get(edit.id) : undefined
    const candidate =
      old && edit
        ? 'remove' in edit
          ? this.deletedEntry(old)
          : this.editedEntry(old, edit.patch)
        : undefined
    const deleted = new Set(old?.objects.map((item) => item.id))
    if (candidate && !candidate.deleted) for (const item of candidate.objects) deleted.delete(item.id)
    const changes = unlinkRelations(
      entries.map((e) => (e.id === candidate?.id ? candidate : e)).filter((e) => !e.deleted),
      pairs,
      deleted,
    )
    if (candidate && old) {
      // The originating edit can remove media. Commit it last, after all
      // reversible reference updates have been written successfully.
      const i = changes.findIndex((change) => change.after.id === candidate.id)
      const after = i < 0 ? candidate : changes.splice(i, 1)[0].after
      changes.push({ before: old, after })
    }
    for (const change of changes) {
      if (
        analyzing.has(change.before.id) ||
        ['recording', 'importing', 'processing'].includes(change.before.status)
      )
        throw Error(
          t('Дождитесь окончания обработки записи.', 'Wait for the recording to finish processing.'),
        )
      change.after.updatedAt = Math.max(Date.now(), change.before.updatedAt + 1)
      validate(change.after)
    }
    // Validate the entire edit before writing. All changed records use the normal
    // revision/sync path; publish the renderer snapshot only after the batch.
    const written: Entry[] = []
    const previousSettings = this.prefs
    try {
      for (const { before, after } of changes) {
        this.put(after, after.id === edit?.id && 'newTypes' in edit ? edit.newTypes : undefined)
        written.push(before)
      }
    } catch (error) {
      for (const before of written.reverse()) this.put(before)
      if (this.prefs !== previousSettings) this.settings(previousSettings)
      throw error
    }
    return edit && !('remove' in edit) ? this.get(edit.id) : true
  }
  private editedEntry(old: Entry, patch: Partial<Entry>): Entry {
    const updatedAt = Math.max(Date.now(), old.updatedAt + 1)
    const removed =
      old.status !== 'recording' && Array.isArray(patch.objects)
        ? old.objects.filter((object) => !patch.objects!.some((next) => next.id === object.id))
        : []
    return {
      ...old,
      ...patch,
      id: old.id,
      updatedAt,
      ...(removed.length
        ? {
            syncDeletedObjects: [
              ...(Array.isArray(old.syncDeletedObjects) ? old.syncDeletedObjects : []),
              ...removed.map((object) => ({ object, deletedAt: updatedAt })),
            ],
          }
        : {}),
    }
  }
  update(id: string, patch: Partial<Entry>, newTypes?: NewTopicType[]) {
    return this.put(this.editedEntry(this.get(id), patch), newTypes)
  }
  // A partial import has never been published. Don't sync a deletion for it.
  discardImport(id: string) {
    this.discardUnpublished(id, 'importing')
  }
  discardRecording(id: string) {
    this.discardUnpublished(id, 'recording')
  }
  private discardUnpublished(id: string, status: 'recording' | 'importing') {
    checkId(id)
    this.storage.assertWritable()
    if (this.get(id).status !== status) throw Error('Recording already committed')
    this.storage.removeRecording(id)
    unlinkSync(this.storage.path(id))
    this.#index.delete(id)
    this.#revision++
    this.#availability.delete(id)
  }
  private attachmentKey(id: string, fileId: string, preview: boolean) {
    checkId(id)
    checkId(fileId)
    const dir = join(this.root, id)
    if (existsSync(dir) && !lstatSync(dir).isDirectory()) throw Error('Invalid attachment directory')
    return id + '/attachment-' + fileId + (preview ? '.thumb' : '.bin')
  }
  async addAttachment(id: string, fileId: string, bytes: Buffer, preview?: Buffer) {
    this.storage.assertWritable()
    const key = this.attachmentKey(id, fileId, false)
    if (this.get(id).status !== 'recording') throw Error('Recording has ended')
    mkdirSync(join(this.root, id), { recursive: true, mode: 0o700 })
    await this.storage.writeAttachment(key, bytes)
    if (preview) {
      try {
        await this.storage.writeAttachment(this.attachmentKey(id, fileId, true), preview)
      } catch (error) {
        this.removeAttachment(id, fileId)
        throw error
      }
    }
  }
  removeAttachment(id: string, fileId: string) {
    this.storage.assertWritable()
    for (const preview of [true, false])
      rmSync(this.storage.path(this.attachmentKey(id, fileId, preview)), { force: true })
  }
  private mediaStorage(id: string) {
    if (!this.source || !this.#originalVersions.has(id)) return this.storage
    const info = lstatSync(join(this.source.root, id), { throwIfNoEntry: false })
    if (info && !info.isDirectory()) throw Error('Invalid recording directory')
    return this.source
  }
  attachment(id: string, fileId: string, preview = false) {
    const file = this.get(id).objects.find((o) => o.file?.id === fileId)?.file
    if (!file) return
    const key = this.attachmentKey(id, fileId, preview)
    const media = this.mediaStorage(id)
    const path = media.path(key)
    if (!existsSync(path)) return
    const info = lstatSync(path)
    if (!info.isFile() || info.size > (preview ? maxRecordingPreviewBytes : file.size) + 28)
      throw Error('Invalid attachment')
    const bytes = media.read(key)
    if (!preview && bytes.length !== file.size) throw Error('Invalid attachment size')
    return bytes
  }
  readMarkdownAttachment(id: string, fileId: string) {
    const entry = this.get(id)
    const file = entry.objects.find((topic) => topic.file?.id === fileId)?.file
    const bytes = file && isMarkdownFile(file) && this.attachment(id, fileId)
    if (!bytes)
      throw Error(
        t(
          'Markdown-файл недоступен на этом устройстве.',
          'This Markdown file is unavailable on this device.',
        ),
      )
    let text: string
    try {
      text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes)
    } catch {
      throw Error(t('Файл должен быть в кодировке UTF-8.', 'The file must use UTF-8 encoding.'))
    }
    return {
      text,
      revision: entry.updatedAt,
      editable:
        entry.status !== 'recording' &&
        entry.status !== 'processing' &&
        !this.#originalVersions.has(id),
    }
  }
  saveMarkdownAttachment(id: string, fileId: string, revision: number, text: string) {
    const original = this.readMarkdownAttachment(id, fileId)
    if (!original.editable || original.revision !== revision)
      throw Error(
        t(
          'Запись изменилась. Скопируйте текст и откройте файл заново.',
          'The recording changed. Copy your text and reopen the file.',
        ),
      )
    if (typeof text !== 'string' || Buffer.byteLength(text) > maxRecordingFileBytes)
      throw Error(t('Файл слишком большой.', 'The file is too large.'))
    const bom = original.text.startsWith('\ufeff') ? '\ufeff' : ''
    const crlf = original.text.includes('\r\n') && !original.text.replaceAll('\r\n', '').includes('\n')
    const bytes = Buffer.from(bom + (crlf ? text.replace(/(?<!\r)\n/g, '\r\n') : text))
    if (bytes.length > maxRecordingFileBytes)
      throw Error(t('Файл слишком большой.', 'The file is too large.'))
    const nextId = randomUUID()
    // Write new bytes first so the existing metadata remains readable until
    // the entry publishes its new size and attachment ID.
    this.storage.write(this.attachmentKey(id, nextId, false), bytes)
    try {
      this.update(id, {
        objects: this.get(id).objects.map((topic) =>
          topic.file?.id === fileId
            ? { ...topic, file: { ...topic.file, id: nextId, size: bytes.length } }
            : topic,
        ),
      })
    } catch (error) {
      if (!this.get(id).objects.some((topic) => topic.file?.id === nextId)) {
        this.removeAttachment(id, nextId)
        throw error
      }
    }
    return true
  }
  remove(id: string) {
    this.put(this.deletedEntry(this.get(id)))
  }
  private deletedEntry(old: Entry) {
    const updatedAt = Math.max(Date.now(), old.updatedAt + 1)
    const snapshots = [
      ...(Array.isArray(old.syncDeletedObjects) ? old.syncDeletedObjects : []),
      ...(old.objectRecord ? old.objects.map((object) => ({ object, deletedAt: updatedAt })) : []),
    ]
    return {
      id: old.id,
      deleted: true,
      updatedAt,
      ...(old.objectRecord ? { objectRecord: true } : {}),
      ...(old.syncConflictOf ? { syncConflictOf: old.syncConflictOf } : {}),
      ...(snapshots.length ? { syncDeletedObjects: snapshots } : {}),
    } as Entry
  }
  audio(id: string, name: string, data?: Buffer) {
    checkId(id)
    if (!filename.test(name)) throw Error('Неверное имя аудиофайла')
    if (data) {
      if (this.#originalVersions.has(id)) throw Error('Original audio is read-only')
      this.storage.assertWritable()
      this.#digests.delete(id + '/' + name)
      this.#availability.delete(id)
      const directory = join(this.root, id)
      if (existsSync(directory) && !lstatSync(directory).isDirectory())
        throw Error('Invalid audio directory')
      mkdirSync(directory, { recursive: true, mode: 0o700 })
      this.storage.write(id + '/' + name, data)
      this.#revision++
      return data
    }
    return this.mediaStorage(id).read(id + '/' + name)
  }
  available(id: string) {
    const cached = this.#availability.get(id)
    if (cached !== undefined) return cached
    const e = this.get(id)
    const media = this.mediaStorage(id)
    const ready =
      e.tracks.length > 0 && e.tracks.every((t) => existsSync(media.path(id + '/' + t.name)))
    this.#availability.set(id, ready)
    return ready
  }
  store(): SyncStore {
    if (this.source) throw Error('Sync is unavailable in the original library preview')
    const stateKey = (repo: string) =>
      'sync-' + createHash('sha256').update(repo.toLowerCase()).digest('hex')
    return {
      settings: settingsAdapter(
        () => this.prefs,
        (next) => this.settings(next, true),
      ),
      // Capture can begin while a previous sync is already waiting for GitHub.
      // Unpublished drafts are local, including any subsequently discarded files.
      list: async () => Array.from(this.#index.values()).filter((e) => e.status !== 'recording'),
      put: async (item, expected) => {
        const local = this.#index.get(item.id)
        if (expected !== undefined && (local?.updatedAt ?? null) !== (expected?.updatedAt ?? null))
          throw Error('Запись изменилась во время синхронизации. Повторите попытку.')
        this.put(item as Entry)
      },
      listAudio: async (id) => {
        checkId(id)
        const dir = join(this.root, id)
        return existsSync(dir)
          ? readdirSync(dir)
              .filter((n) => n.endsWith(this.storage.encrypted ? '.flac.box' : '.flac'))
              .map((n) => n.replace(/\.box$/, ''))
              .filter((n) => filename.test(n))
              .sort()
          : []
      },
      // Avoid reading and decrypting the whole archive every two minutes.
      audioDigest: async (id, name) => {
        checkId(id)
        if (!filename.test(name)) throw Error('Неверное имя аудиофайла')
        const key = id + '/' + name
        const info = await stat(this.storage.path(key))
        const cached = this.#digests.get(key)
        if (cached && cached.mtime === info.mtimeMs && cached.size === info.size) return cached.digest
        if (info.size > 6 * 1024 * 1024 + 28) throw Error('Слишком большой фрагмент аудио')
        const digest = createHash('sha256').update(this.audio(id, name)).digest('hex')
        this.#digests.delete(key)
        this.#digests.set(key, { mtime: info.mtimeMs, size: info.size, digest })
        if (this.#digests.size > maxCachedDigests) {
          const oldest = this.#digests.keys().next()
          if (!oldest.done) this.#digests.delete(oldest.value)
        }
        return digest
      },
      readAudio: async (id, name) => this.audio(id, name),
      writeAudio: async (id, name, data) => {
        this.audio(id, name, data)
      },
      readState: async (repo) => this.json(stateKey(repo)) as SyncState | undefined,
      writeState: async (repo, state) => {
        this.storage.write(stateKey(repo), Buffer.from(JSON.stringify(state)))
      },
    }
  }
}
