import { stat } from 'node:fs/promises'
import { basename, extname, isAbsolute } from 'node:path'
import { setImmediate } from 'node:timers/promises'
import { entry, type ImportStatus, type Preferences } from './domain'
import { t } from './i18n'
import { ingest } from './media'
import type { Jobs } from './processing'
import type { Vault } from './vault'

type FileJob = { path: string; kind: 'meeting' | 'note' }
type Work = FileJob | { id: string }
const empty = (): ImportStatus => ({
  phase: 'reading',
  total: 0,
  completed: 0,
  ready: 0,
  pending: 0,
  failed: 0,
  retryable: 0,
  issues: [],
  file: '',
})

// Only paths and IDs wait here. A single consumer owns decoding, ASR and optional analysis.
export class ImportQueue {
  private work: Work[] = []
  private pending: string[] = []
  private controller?: AbortController
  private finished = Promise.resolve()
  status?: ImportStatus
  constructor(
    private vault: Vault,
    private jobs: Pick<Jobs, 'transcribeImport'>,
    private update: () => void,
    private notice: (message: string) => void,
    private decode = ingest,
  ) {}
  get busy() {
    return !!this.controller
  }
  add(paths: string[], kind: FileJob['kind']) {
    return this.append(paths.map((path) => ({ path, kind })))
  }
  transcribePending(model = this.vault.prefs.meeting) {
    if (this.busy) return
    const available = new Set(
      this.vault
        .all()
        .filter((e) => e.status === 'pending' || e.status === 'failed')
        .map((e) => e.id),
    )
    const work = this.pending
      .filter((id) => available.has(id) && this.vault.available(id))
      .map((id) => ({ id }))
    if (!work.length) return this.dismiss()
    return this.append(work, model)
  }
  dismiss() {
    if (this.busy) return
    this.pending = []
    this.status = undefined
    this.update()
  }
  stop() {
    if (this.controller && this.status) {
      this.status.phase = 'stopping'
      this.controller.abort()
      this.update()
    }
    return this.finished
  }
  private append(work: Work[], model?: Preferences['meeting']) {
    if (!work.length) return
    if (this.controller?.signal.aborted)
      throw Error(t('Дождитесь остановки импорта.', 'Wait for imports to stop.'))
    // Consecutive drops with auto-transcription off form one manual queue,
    // even if the previous small file finished before the next drop.
    const extend =
      !model &&
      !this.vault.prefs.autoTranscribe &&
      this.status?.phase === 'complete' &&
      !this.status.model &&
      this.pending.length &&
      work.every((item) => 'path' in item)
    if (!this.busy && !extend) {
      this.pending = []
      this.status = empty()
      // Pin the chosen engine for this batch. A preference change while importing
      // must never route the remaining local files to an online service.
      this.status.model =
        model ?? (this.vault.prefs.autoTranscribe ? this.vault.prefs.meeting : undefined)
    }
    const state = this.status!
    for (const job of work) this.work.push(job)
    state.total += work.length
    if (!this.controller) {
      this.controller = new AbortController()
      this.finished = this.run(state, this.controller.signal)
    } else this.update()
    return this.finished
  }
  private async run(state: ImportStatus, signal: AbortSignal) {
    try {
      while (this.work.length && !signal.aborted) {
        const job = this.work[0]
        state.file = ''
        state.entryId = undefined
        try {
          let id: string
          if ('path' in job) {
            state.phase = 'reading'
            const path = job.path
            state.file = typeof path === 'string' ? basename(path) : ''
            this.update()
            if (!isMediaPath(path) || !(await stat(path).catch(() => null))?.isFile())
              throw Error(
                t('Формат не поддерживается или файл недоступен.', 'Unsupported or inaccessible file.'),
              )
            signal.throwIfAborted()
            const item = entry(job.kind, basename(path, extname(path)), 'Импорт')
            id = item.id
            this.vault.put({ ...item, status: 'importing' })
            state.entryId = id
            this.update()
            try {
              await this.decode(this.vault, id, path, signal)
              signal.throwIfAborted()
              this.vault.update(id, { status: 'pending', message: undefined })
            } catch (error) {
              this.vault.discardImport(id)
              throw error
            }
          } else {
            id = job.id
            state.entryId = id
            state.file = this.vault.get(id).title
          }
          if (state.model) {
            state.phase = 'waiting'
            this.update()
            await this.jobs.transcribeImport(
              id,
              signal,
              (phase) => {
                state.phase = phase
                this.update()
              },
              state.model,
            )
          }
          const result = this.vault.get(id)
          if (result.status === 'ready') state.ready++
          else if (result.status === 'pending') {
            this.pending.push(id)
            state.pending++
          } else throw Error(result.message || t('Не удалось расшифровать', 'Transcription failed'))
        } catch (error) {
          if (signal.aborted) break
          state.failed++
          state.issues.push({
            file: state.file,
            message: error instanceof Error ? error.message : String(error),
          })
          // Failed decoding has no saved recording. Failed ASR can reuse its audio.
          if (
            state.entryId &&
            state.phase !== 'reading' &&
            this.vault
              .all()
              .some((e) => e.id === state.entryId && (e.status === 'pending' || e.status === 'failed'))
          ) {
            this.pending.push(state.entryId)
            state.retryable++
          }
        }
        state.completed++
        this.work.shift()
        // Yield even for a long sequence of unsupported paths so Stop remains responsive.
        if (state.completed % 25 === 0) await setImmediate()
      }
    } finally {
      if (signal.aborted) {
        // Already-imported files can be resumed without decoding them again.
        for (const job of this.work) {
          if ('id' in job) this.pending.push(job.id)
        }
        state.pending = this.pending.length - state.retryable
      }
      this.controller = undefined
      this.work = []
      state.entryId = undefined
      state.phase = signal.aborted ? 'stopped' : 'complete'
      if (!signal.aborted && state.total === 1 && state.ready === 1) {
        this.status = undefined
        this.pending = []
      }
      this.update()
      if (state.ready && !signal.aborted)
        this.notice(
          t('Расшифровка готова', 'Transcription complete') +
            ' · ' +
            (state.total === 1 ? state.file : state.ready + ' / ' + state.total),
        )
    }
  }
}

function isMediaPath(path: string) {
  return (
    typeof path === 'string' &&
    isAbsolute(path) &&
    !path.startsWith('\\\\') &&
    !path.startsWith('//') &&
    extensions.has(extname(path).slice(1).toLowerCase())
  )
}

export const audioExtensions = [
  'wav',
  'wave',
  'mp3',
  'webm',
  'ogg',
  'oga',
  'opus',
  'm4a',
  'm4b',
  'aac',
  'flac',
  'aiff',
  'aif',
  'aifc',
  'wma',
  'caf',
  'amr',
  'alac',
  'mka',
  'mp2',
  'ac3',
  'au',
  'ape',
  'weba',
  'spx',
  '3ga',
]
export const videoExtensions = ['mp4', 'mkv', 'mov', 'avi', 'm4v', 'webm', '3gp', 'wmv', 'mpeg', 'mpg']
const extensions = new Set([...audioExtensions, ...videoExtensions])
