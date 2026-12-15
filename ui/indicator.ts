import type { CompactStatus } from '../desktop/compact-progress'
import type { Indicator, OverlayCommand } from '../desktop/dictation-overlay'

declare global {
  interface Window {
    indicator: {
      subscribe: (fn: (s: Indicator | CompactStatus) => void) => void
      cancel: (session: number) => void
      control: (session: number, cmd: OverlayCommand) => void
    }
  }
}
const el = (id: string) => document.getElementById(id)!
const pill = el('pill'),
  timer = el('timer'),
  pause = el('pause') as HTMLButtonElement,
  stop = el('stop'),
  message = el('message-text')
const bars = Array.from({ length: 17 }, () => el('wave').appendChild(document.createElement('i')))
const levels = new Float32Array(bars.length)
let session = 0
let phase: Indicator['phase'] | undefined

function time(ms: number) {
  const seconds = Math.floor(ms / 1000)
  return [Math.floor(seconds / 60), seconds % 60].map((n) => String(n).padStart(2, '0')).join(':')
}
pause.onclick = () => window.indicator.control(session, 'pause')
stop.onclick = () => window.indicator.control(session, 'stop')
window.indicator.subscribe((s) => {
  const en = s.language === 'en'
  if (!('mic' in s)) {
    document.documentElement.lang = s.language
    const progress = el('progress')
    const cancel = el('cancel-job')
    const transcribing = s.phase === 'transcribing'
    const label = transcribing ? (en ? 'Transcribing' : 'Расшифровка') : en ? 'Analysis' : 'Анализ'
    const text = transcribing ? s.percent + '%' : label
    progress.style.colorScheme = s.theme === 'system' ? 'light dark' : s.theme
    progress.hidden = false
    progress.dataset.phase = s.phase
    el('progress-text').textContent = text
    el('progress-text').ariaLabel = transcribing ? label + ' ' + text : label
    cancel.ariaLabel = cancel.title = transcribing
      ? en
        ? 'Stop transcription'
        : 'Остановить расшифровку'
      : en
        ? 'Stop analysis'
        : 'Остановить анализ'
    cancel.onclick = () => window.indicator.cancel(s.session)
    return
  }
  if (session !== s.session) {
    session = s.session
    document.documentElement.lang = s.language
    levels.fill(0)
    bars.forEach((bar) => {
      bar.style.transform = 'scaleY(1)'
      bar.dataset.level = '1'
    })
    phase = undefined
    pill.hidden = false
    stop.ariaLabel = stop.title = en ? 'Finish dictation' : 'Завершить диктовку'
  }
  const paused = s.phase === 'paused'
  if (phase !== s.phase) {
    phase = s.phase
    pill.dataset.phase = phase
    pause.disabled = phase === 'starting'
    pause.ariaLabel = pause.title = paused ? (en ? 'Resume' : 'Продолжить') : en ? 'Pause' : 'Пауза'
    if (phase === 'done') message.textContent = en ? '✓  Saved' : '✓  Сохранено'
    if (phase === 'failed')
      message.textContent = s.noSpeech
        ? en
          ? 'No speech detected'
          : 'Речь не услышана'
        : en
          ? 'Check dictations'
          : 'Проверьте диктовки'
  }
  if (phase === 'processing') {
    message.textContent =
      (en ? 'Transcribing' : 'Расшифровка') + (s.percent ? ' · ' + s.percent + '%' : '…')
    return
  }
  if (phase === 'failed' || phase === 'done') return
  const label = time(s.elapsed)
  if (timer.textContent !== label) timer.textContent = label
  const desc = paused
    ? en
      ? 'Paused'
      : 'Пауза'
    : phase === 'starting'
      ? en
        ? 'Starting microphone'
        : 'Включаем микрофон'
      : s.handsFree
        ? en
          ? 'Hands-free dictation'
          : 'Диктовка без удержания'
        : en
          ? 'Dictating'
          : 'Идёт диктовка'
  pill.title = desc
  pill.ariaLabel = desc
  if (paused) return
  // One sample per existing 100 ms meter tick. Silence settles to a dotted baseline.
  levels.copyWithin(0, 1)
  const mic = Number.isFinite(s.mic) ? Math.min(1, Math.max(0, s.mic)) : 0
  levels[levels.length - 1] = mic <= 0.003 ? 0 : Math.min(1, Math.sqrt(mic) * 1.65)
  bars.forEach((bar, i) => {
    const scale = 1 + Math.round(9 * levels[i])
    if (bar.dataset.level !== String(scale)) {
      bar.style.transform = 'scaleY(' + scale + ')'
      bar.dataset.level = String(scale)
    }
  })
})
