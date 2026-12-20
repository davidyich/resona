import { t } from './i18n'
import { engineLabel, type MeetingPerformance } from '../speech/backend'
import { resolveModel } from '../speech/models'
import { byTime, noSpeechMessage, dictationText, transcript, type Settings } from './domain'
import { cleanupDictation } from './dictation-cleanup'
import { recognize, type DictationDraft } from './recognize'
import type { Vault } from './vault'
import { analysisNotes, analyze } from './analysis'
import { analyzedDescription } from './recording-description'
import { customTypeNames, topicKey } from './objects'
import { applySuggestions } from './suggestions'
import { vocabularyReplacer } from './vocabulary'
export { noSpeechMessage } from './domain'
export const errorText = (err: unknown) => (err instanceof Error ? err.message : String(err))
const automaticAnalysis = (p: Settings) => p.autoIndex && !!p.keys[p.provider]?.trim()
export class Jobs {
  readonly transcribing = new Set<string>()
  readonly progress: Record<string, number> = {}
  readonly devices: Record<string, import('../speech/backend').SpeechDevice> = {}
  declare lastMeetingPerformance?: MeetingPerformance
  readonly analyzing = new Set<string>()
  private jobs: Promise<void> = Promise.resolve()
  private dictations: Promise<void> = Promise.resolve()
  private transcriptionControllers = new Map<string, AbortController>()
  private analysisControllers = new Map<string, AbortController>()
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
  cancel(id: string, phase: 'transcribing' | 'analyzing') {
    const controller = (
      phase === 'transcribing' ? this.transcriptionControllers : this.analysisControllers
    ).get(id)
    if (!controller) return false
    controller.abort()
    return true
  }
  async index(id: string, p: Settings = this.vault.prefs, signal?: AbortSignal) {
    if (this.analyzing.has(id) || this.transcribing.has(id)) return
    if (signal?.aborted) return
    const e = this.vault.get(id)
    if (e.kind === 'dictation') return
    if (!e.segments.length) throw Error('Сначала расшифруйте запись')
    const controller = new AbortController()
    signal = signal ? AbortSignal.any([signal, controller.signal]) : controller.signal
    const finish = () => {
      if (this.analysisControllers.get(id) !== controller) return
      this.analysisControllers.delete(id)
      this.analyzing.delete(id)
      signal.removeEventListener('abort', finish)
      this.update()
    }
    this.analysisControllers.set(id, controller)
    this.analyzing.add(id)
    signal.addEventListener('abort', finish, { once: true })
    try {
      this.update()
      const data = await analyze(
        p,
        e,
        p.showObjects && p.objectMode !== 'off'
          ? customTypeNames(this.vault.all(), this.vault.prefs.topicStyles)
          : [],
        () => this.vault.prefs,
        () => this.vault.all(),
        signal,
      )
      signal.throwIfAborted()
      const now = this.vault.get(id)
      if (now.updatedAt !== e.updatedAt)
        throw Error('Во время анализа запись изменилась. Запустите анализ ещё раз.')
      const notes = analysisNotes(now.notes, now.analysisSummary, data.notes)
      const prefs = this.vault.prefs
      const pending = now.suggestions ?? []
      const known = new Map(pending.map((item) => [topicKey(item), item.id]))
      const knownLinks = new Map(pending.filter((t) => t.existingId).map((t) => [t.existingId, t.id]))
      const automatic = prefs.objectMode === 'automatic' && p.objectMode === 'automatic'
      // Keep outstanding reviews and their IDs when a recording is analyzed again.
      const aliases = new Map(
        data.objects.map((item) => [
          item.id,
          (item.existingId && knownLinks.get(item.existingId)) || known.get(topicKey(item)),
        ]),
      )
      const incoming = data.objects
        .filter((item) => !aliases.get(item.id))
        .map((item) => ({ ...item, related: item.related?.map((id) => aliases.get(id) ?? id) }))
      const proposals = [...pending, ...incoming]
      const { objects, objectLinks, suggestions } =
        automatic && incoming.length
          ? applySuggestions({ ...now, suggestions: proposals }, incoming, pending)
          : { ...now, suggestions: proposals.length ? proposals : undefined }
      this.vault.update(id, {
        notes,
        ...analyzedDescription(now, data.description),
        ...(now.titleSource === 'default' && data.title
          ? { title: data.title, titleSource: 'ai' as const }
          : {}),
        analysisSummary: data.notes && notes.includes(data.notes) ? data.notes : now.analysisSummary,
        objects,
        objectLinks,
        suggestions,
      })
    } catch (error) {
      if (!signal.aborted) throw error
    } finally {
      finish()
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
    if (signal.aborted || !['pending', 'failed'].includes(this.vault.get(id).status)) return
    // Imports share the cancelable queue, including their time behind manual jobs.
    const completed = await this.enqueue(id, undefined, undefined, signal, model, () =>
      stage('transcribing'),
    )
    if (
      !completed ||
      signal.aborted ||
      this.vault.get(id).status !== 'ready' ||
      !automaticAnalysis(this.vault.prefs)
    )
      return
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
    started?: () => void,
  ) {
    if (this.transcribing.has(id)) return
    if (signal?.aborted) return
    const previous = this.vault.get(id)
    const kind = previous.kind,
      p = { ...this.vault.prefs, meeting }
    if (!this.vault.available(id))
      throw Error('Аудио нет на этом устройстве. Включите синхронизацию звука.')
    this.cancel(id, 'analyzing')
    const external = signal
    const controller = new AbortController()
    signal = signal ? AbortSignal.any([signal, controller.signal]) : controller.signal
    const workSignal = signal
    let running = false
    let resolve!: (completed: boolean) => void
    const completed = new Promise<boolean>((done) => {
      resolve = done
    })
    const finish = (completed = false, settle = true) => {
      workSignal.removeEventListener('abort', aborted)
      if (this.transcriptionControllers.get(id) === controller) {
        this.transcriptionControllers.delete(id)
        delete this.progress[id]
        delete this.devices[id]
        this.transcribing.delete(id)
        this.onProgress(this.progress)
        this.update()
      }
      if (settle) resolve(completed)
    }
    const aborted = () => {
      if (this.transcriptionControllers.get(id) !== controller) return
      draft?.cancel()
      // Only status belongs to this job; saved text, notes and audio stay intact.
      this.vault.update(id, {
        status: this.vault.get(id).segments.length || previous.status === 'ready' ? 'ready' : 'pending',
        message: undefined,
      })
      // Active callers wait for their resources to close; a queued slot can
      // settle immediately without waiting for an unrelated recording.
      finish(false, !running)
    }
    this.transcriptionControllers.set(id, controller)
    workSignal.addEventListener('abort', aborted, { once: true })
    this.vault.update(id, { status: 'processing', message: undefined })
    this.transcribing.add(id)
    this.progress[id] = 0
    const run = async () => {
      if (workSignal.aborted) return
      running = true
      let autoIndex = false
      let success = false
      try {
        started?.()
        workSignal.throwIfAborted()
        const e = this.vault.get(id)
        const model = e.kind === 'dictation' ? p.dictation : p.meeting
        // Avoid opening every unrelated weight file on the path to insertion.
        const installed = model === 'openai' || (await resolveModel(this.dir, model))
        workSignal.throwIfAborted()
        if (
          !installed ||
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
        const startedAt = performance.now()
        const stats: MeetingPerformance = {
          durationMs: e.duration,
          elapsedMs: 0,
          encodeMs: 0,
          decodeMs: 0,
          peakWorkerRss: 0,
          parallel: 0,
          recognizeMs: 0,
          separationMs: 0,
          vadMs: 0,
          devices: [],
        }
        const segments = await recognize(
          this.vault,
          e,
          p,
          this.dir,
          (value: number) => {
            if (workSignal.aborted) return
            const percent = Math.max(0, Math.min(99, Math.floor(value * 100)))
            if (percent !== (this.progress[id] ?? -1)) {
              this.progress[id] = percent
              this.onProgress(this.progress)
            }
          },
          await draft?.finish(p),
          workSignal,
          {
            // Validate the GGUF once per recording, not once per VAD region.
            localPath: typeof installed === 'string' ? installed : undefined,
            stats:
              typeof __RESONA_TEST_TOOLS__ !== 'undefined' && __RESONA_TEST_TOOLS__ ? stats : undefined,
            onDevice: (device) => {
              if (workSignal.aborted || kind === 'dictation' || model !== 'gigaam4') return
              if (device.measured) {
                stats.encodeMs += device.measured.encodeMs
                stats.decodeMs += device.measured.decodeMs
                stats.peakWorkerRss = Math.max(stats.peakWorkerRss, device.measured.rss)
                stats.parallel = Math.max(stats.parallel, device.measured.parallel)
                const name = engineLabel(device) + ' · ' + device.device
                if (!stats.devices.includes(name)) stats.devices.push(name)
                stats.fallback ??= device.fallback
                return
              }
              const previous = this.devices[id]
              if (
                previous?.device === device.device &&
                previous.backend === device.backend &&
                previous.stage === device.stage &&
                previous.fallback === device.fallback
              )
                return
              this.devices[id] = device
              this.update()
            },
          },
        )
        workSignal.throwIfAborted()
        if (!segments.some((segment) => segment.text.trim())) throw Error(noSpeechMessage)
        if (
          typeof __RESONA_TEST_TOOLS__ !== 'undefined' &&
          __RESONA_TEST_TOOLS__ &&
          stats.devices.length
        ) {
          stats.elapsedMs = performance.now() - startedAt
          this.lastMeetingPerformance = stats
        }
        const replace = vocabularyReplacer(
          this.vault.prefs.showVocabulary ? this.vault.prefs.vocabulary : [],
        )
        const ordered = segments.sort(byTime)
        const originalDictation = e.kind === 'dictation' ? dictationText(ordered) : undefined
        let prepared = ordered.map((segment) => ({ ...segment, text: replace(segment.text) }))
        if (e.kind === 'dictation')
          prepared = await cleanupDictation(prepared, p, () => this.vault.prefs, workSignal)
        workSignal.throwIfAborted()
        const next = this.vault.update(id, {
          segments: prepared,
          ...(e.kind === 'dictation' ? { originalDictation } : {}),
          status: 'ready',
          message: undefined,
        })
        success = true
        this.progress[id] = 100
        this.onProgress(this.progress)
        if (insert) insert(transcript(next))
        if (!external && e.kind !== 'dictation')
          this.notice(t('Расшифровка готова', 'Transcription complete') + ' · ' + next.title)
        autoIndex = !external && automaticAnalysis(this.vault.prefs) && e.kind !== 'dictation'
      } catch (err) {
        if (workSignal.aborted) return
        const message = errorText(err)
        this.vault.update(id, { status: 'failed', message })
        if (!external) this.notice(message)
      } finally {
        finish(success)
        // Expose one phase at a time, so Stop always targets the current work.
        if (autoIndex && !workSignal.aborted)
          void this.index(id).catch((err) => this.notice(errorText(err)))
      }
    }
    if (kind === 'dictation')
      this.dictations = this.dictations.then(run).catch((err) => this.notice(errorText(err)))
    else this.jobs = this.jobs.then(run).catch((err) => this.notice(errorText(err)))
    this.update()
    return completed
  }
}
