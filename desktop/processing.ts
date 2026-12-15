import { t } from './i18n'
import { listModels } from '../speech'
import { byTime, noSpeechMessage, dictationText, transcript, type Settings } from './domain'
import { cleanupDictation } from './dictation-cleanup'
import { recognize, type DictationDraft } from './recognize'
import type { Vault } from './vault'
import { analysisNotes, analyze } from './analysis'
import { customTypeNames, topicKey } from './objects'
import { newSuggestions } from './suggestions'
import { vocabularyReplacer } from './vocabulary'
export { noSpeechMessage } from './domain'
export const errorText = (err: unknown) => (err instanceof Error ? err.message : String(err))
export class Jobs {
  readonly transcribing = new Set<string>()
  readonly progress: Record<string, number> = {}
  readonly analyzing = new Set<string>()
  private jobs: Promise<void> = Promise.resolve()
  private dictations: Promise<void> = Promise.resolve()
  constructor(
    private vault: Vault,
    private dir: string,
    private update: () => void,
    private notice: (text: string) => void,
    private onProgress: (data: Record<string, number>) => void,
  ) {}
  get busy() {
    return !!(this.transcribing.size + this.analyzing.size)
  }
  async index(id: string, p: Settings = this.vault.prefs, signal?: AbortSignal) {
    if (this.analyzing.has(id)) return
    const e = this.vault.get(id)
    if (e.kind === 'dictation') return
    if (!e.segments.length) throw Error('Сначала расшифруйте запись')
    this.analyzing.add(id)
    try {
      this.update()
      const data = await analyze(
        p,
        e,
        p.showObjects && p.objectMode !== 'off' ? customTypeNames(this.vault.all()) : [],
        () => this.vault.prefs,
        () => this.vault.all(),
        signal,
      )
      signal?.throwIfAborted()
      const now = this.vault.get(id)
      if (now.updatedAt !== e.updatedAt)
        throw Error('Во время анализа запись изменилась. Запустите анализ ещё раз.')
      const notes = analysisNotes(now.notes, now.analysisSummary, data.notes)
      const prefs = this.vault.prefs
      const pending = now.suggestions ?? []
      const known = new Map(pending.map((item) => [topicKey(item), item.id]))
      const fresh =
        p.objectMode === 'off' || !data.objects.length
          ? []
          : newSuggestions(data.objects, this.vault.all(), prefs)
      const automatic = prefs.objectMode === 'automatic' && p.objectMode === 'automatic'
      // A repeated analysis must not discard, duplicate or auto-approve a previous review.
      const aliases = new Map(fresh.map((item) => [item.id, known.get(topicKey(item))]))
      const incoming = fresh
        .filter((item) => !aliases.get(item.id))
        .map((item) => ({
          ...item,
          related: item.related?.flatMap((id) => {
            const pendingId = aliases.get(id)
            return pendingId ? (automatic ? [] : [pendingId]) : [id]
          }),
        }))
      const remaining = automatic ? pending : [...pending, ...incoming]
      this.vault.update(id, {
        notes,
        ...(now.titleSource === 'default' && data.title
          ? { title: data.title, titleSource: 'ai' as const }
          : {}),
        analysisSummary: data.notes && notes.includes(data.notes) ? data.notes : now.analysisSummary,
        objects: automatic ? [...now.objects, ...incoming] : now.objects,
        suggestions: remaining.length ? remaining : undefined,
      })
    } finally {
      this.analyzing.delete(id)
      this.update()
    }
  }
  afterCapture(id: string, insert?: (text: string) => void, draft?: DictationDraft) {
    if (this.vault.get(id).kind !== 'dictation' && !this.vault.prefs.autoTranscribe) {
      this.vault.update(id, { status: 'pending', message: undefined })
      this.update()
      return
    }
    this.enqueue(id, insert, draft)
  }
  async transcribeImport(
    id: string,
    signal: AbortSignal,
    stage: (phase: 'transcribing' | 'analyzing') => void,
    model = this.vault.prefs.meeting,
  ) {
    // Don't retain an imported file behind a long manual job after cancellation.
    while (
      this.transcribing.size &&
      [...this.transcribing].some((key) => this.vault.get(key).kind !== 'dictation')
    ) {
      if (signal.aborted) return
      await new Promise<void>((resolve) => {
        const done = () => {
          signal.removeEventListener('abort', done)
          resolve()
        }
        signal.addEventListener('abort', done, { once: true })
        void this.jobs.then(done)
      })
    }
    if (signal.aborted || !['pending', 'failed'].includes(this.vault.get(id).status)) return
    stage('transcribing')
    await this.enqueue(id, undefined, undefined, signal, model)
    if (signal.aborted || this.vault.get(id).status !== 'ready' || !this.vault.prefs.autoIndex) return
    stage('analyzing')
    try {
      await this.index(id, this.vault.prefs, signal)
    } catch (error) {
      if (!signal.aborted) this.notice(errorText(error))
    }
  }
  enqueue(
    id: string,
    insert?: (text: string) => void,
    draft?: DictationDraft,
    signal?: AbortSignal,
    meeting = this.vault.prefs.meeting,
  ) {
    if (this.transcribing.has(id)) return
    const kind = this.vault.get(id).kind,
      p = { ...this.vault.prefs, meeting }
    if (!this.vault.available(id))
      throw Error('Аудио нет на этом устройстве. Включите синхронизацию звука.')
    this.vault.update(id, { status: 'processing', message: undefined })
    this.transcribing.add(id)
    this.progress[id] = 0
    const run = async () => {
      try {
        const e = this.vault.get(id)
        const model = e.kind === 'dictation' ? p.dictation : p.meeting
        const local = (await listModels(this.dir)).find((m) => m.id === model)
        signal?.throwIfAborted()
        if (
          !local?.installed ||
          (model === 'openai' && (!p.keys.openai || this.vault.prefs.meeting !== 'openai'))
        ) {
          const message =
            model === 'openai'
              ? t(
                  'Выберите OpenAI и добавьте ключ для расшифровки.',
                  'Select OpenAI and add an API key to transcribe.',
                )
              : 'Скачайте модель в настройках голоса и запустите расшифровку.'
          this.vault.update(id, { status: 'pending', message })
          if (insert) this.notice(message)
          return
        }
        const segments = await recognize(
          this.vault,
          e,
          p,
          this.dir,
          (value: number) => {
            const percent = Math.max(0, Math.min(99, Math.floor(value * 100)))
            if (percent !== (this.progress[id] ?? -1)) {
              this.progress[id] = percent
              this.onProgress(this.progress)
            }
          },
          await draft?.finish(p),
          signal,
        )
        signal?.throwIfAborted()
        if (!segments.some((segment) => segment.text.trim())) throw Error(noSpeechMessage)
        const replace = vocabularyReplacer(this.vault.prefs.vocabulary)
        const ordered = segments.sort(byTime)
        const originalDictation = e.kind === 'dictation' ? dictationText(ordered) : undefined
        let prepared = ordered.map((segment) => ({ ...segment, text: replace(segment.text) }))
        if (e.kind === 'dictation')
          prepared = await cleanupDictation(prepared, p, () => this.vault.prefs, signal)
        signal?.throwIfAborted()
        const next = this.vault.update(id, {
          segments: prepared,
          ...(e.kind === 'dictation' ? { originalDictation } : {}),
          status: 'ready',
          message: undefined,
        })
        this.progress[id] = 100
        this.onProgress(this.progress)
        if (insert) insert(transcript(next))
        if (!signal && e.kind !== 'dictation')
          this.notice(t('Расшифровка готова', 'Transcription complete') + ' · ' + next.title)
        if (!signal && this.vault.prefs.autoIndex && e.kind !== 'dictation') {
          void this.index(id).catch((err) => this.notice(errorText(err)))
        }
      } catch (err) {
        if (signal?.aborted) {
          this.vault.update(id, { status: 'pending', message: undefined })
          return
        }
        const message = errorText(err)
        this.vault.update(id, { status: 'failed', message })
        if (!signal) this.notice(message)
      } finally {
        delete this.progress[id]
        this.transcribing.delete(id)
        this.update()
      }
    }
    if (kind === 'dictation')
      this.dictations = this.dictations.then(run).catch((err) => this.notice(errorText(err)))
    else this.jobs = this.jobs.then(run).catch((err) => this.notice(errorText(err)))
    this.update()
    return kind === 'dictation' ? this.dictations : this.jobs
  }
}
