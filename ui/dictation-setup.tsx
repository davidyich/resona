import { useState, useRef, useEffect } from 'react'
import { Download, Square, Mic } from 'lucide-react'
import { dictationText, type Snapshot } from '../desktop/domain'
import { t, translateMessage } from '../desktop/i18n'
import { call, modelNames, modelSize } from './common'
import { ModelDownloadProgress } from './model-download-progress'
import { meetingChoices, dictationChoices } from './model-accuracy'
import { shortcutLabel } from './shortcut'
import { Select } from './controls'
import { Spinner } from './spinner'
import { dictationModel, type GuideAction } from './setup-guide'
type FullStep = { s: Snapshot; busy: boolean; run: GuideAction; next: () => void }
export function ModelStep({ s, busy, run, next, meeting = false }: FullStep & { meeting?: boolean }) {
  const [picked, pick] = useState(() =>
    meeting
      ? s.prefs.meetingChosen && s.prefs.meeting !== 'gigaam'
        ? s.prefs.meeting
        : meetingChoices(s.prefs)[0]
      : dictationModel(s),
  )
  const [options, showOptions] = useState(false)
  const picker = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (options) picker.current?.querySelector('button')?.focus()
  }, [options])
  const [stopping, stop] = useState(false)
  const [failed, fail] = useState(false)
  const alive = useRef(true)
  useEffect(() => {
    alive.current = true
    return () => {
      alive.current = false
    }
  }, [])
  const model = s.models.find((item) => item.id === picked)!
  const progress = s.downloads[picked]
  const choices = meeting ? meetingChoices(s.prefs) : dictationChoices(s.prefs)
  const cloud = picked === 'openai'
  const confirm = meeting ? t('Включить расшифровку', 'Enable transcription') : t('Дальше', 'Next')
  const select = async () => {
    fail(false)
    stop(false)
    if (!model.installed) {
      const installed = await run({ op: 'install', id: picked })
      if (!installed) {
        fail(true)
        return
      }
    }
    if (!alive.current) return
    if (
      (meeting || picked !== s.prefs.dictation) &&
      !(await run({
        op: 'settings',
        prefs: meeting
          ? {
              meeting: picked as Snapshot['prefs']['meeting'],
              meetingChosen: true,
              autoTranscribe: true,
            }
          : { dictation: picked as Snapshot['prefs']['dictation'], dictationChosen: true },
      }))
    )
      return
    if (alive.current) next()
  }
  return (
    <>
      <h3>
        {meeting
          ? t('Расшифровывать встречи?', 'Transcribe meetings?')
          : t('Модель диктовки', 'Dictation model')}
      </h3>
      <p>
        {cloud
          ? t(
              'Сейчас выбран OpenAI. Решите, нужно ли отправлять аудио встреч в OpenAI для расшифровки.',
              'You use OpenAI. Choose whether to send meeting audio to OpenAI for transcription.',
            )
          : meeting
            ? t(
                'После записи вы получите текст разговора. Можно оставить только аудио.',
                'Get a transcript after each recording, or just keep the audio.',
              )
            : t(
                'Речь распознаётся на этом устройстве. Подписка не нужна.',
                'Speech is recognized on this device. No subscription needed.',
              )}
      </p>
      {options ? (
        <div className="guide-model-picker" ref={picker}>
          <Select
            aria-label={
              meeting ? t('Модель встреч', 'Meeting model') : t('Модель диктовки', 'Dictation model')
            }
            disabled={busy || progress != null}
            value={picked}
            onChange={(event) => {
              pick(event.target.value as typeof picked)
              fail(false)
              stop(false)
            }}
          >
            {cloud && <option value="openai">OpenAI</option>}
            {choices.map((id) => (
              <option key={id} value={id}>
                {modelNames[id]}
              </option>
            ))}
          </Select>
        </div>
      ) : (
        <div className="guide-device">
          <span>
            <strong>{modelNames[picked]}</strong>
            <small>
              {!cloud && model.installed
                ? t('Уже на устройстве', 'Already on this device')
                : picked === 'gigaam4'
                  ? t('Русский и английский', 'Russian and English')
                  : cloud
                    ? t('Через интернет', 'Cloud service')
                    : t('Несколько языков', 'Multilingual')}
            </small>
          </span>
          {progress == null && (
            <button
              type="button"
              className="secondary guide-model-change"
              disabled={busy}
              onClick={() => showOptions(true)}
            >
              {t('Изменить', 'Change')}
            </button>
          )}
        </div>
      )}
      {failed && !stopping && (
        <p role="status">
          {t(
            'Загрузку можно повторить или выбрать другую модель.',
            'Retry the download or choose another model.',
          )}
        </p>
      )}
      {progress != null ? (
        <ModelDownloadProgress
          fraction={progress}
          label={modelNames[picked]}
          speed={s.downloadSpeeds?.[picked]}
          stopping={stopping}
          cancel={() => {
            stop(true)
            void call({ op: 'cancelInstall', id: picked })
          }}
        />
      ) : (
        <div className="guide-actions">
          {meeting && (
            <button
              className="quiet"
              disabled={busy}
              onClick={async () => {
                if (
                  !s.prefs.autoTranscribe ||
                  (await run({ op: 'settings', prefs: { autoTranscribe: false } }))
                )
                  next()
              }}
            >
              {t('Только запись', 'Record only')}
            </button>
          )}
          <button type="button" className="primary" disabled={busy} onClick={select}>
            {busy ? <Spinner size={15} /> : !model.installed && <Download size={15} />}
            {model.installed ? confirm : t('Скачать', 'Download') + ' · ' + modelSize(model.bytes)}
          </button>
        </div>
      )}
    </>
  )
}

export function TrialStep({ s, busy, run, next }: FullStep) {
  const [id, setId] = useState<string>()
  const started = useRef<string>(undefined)
  const mounted = useRef(true)
  const trial = id ? s.entries.find((entry) => entry.id === id) : undefined
  const recording = !!id && id === s.dictationId
  const processing = !!id && !recording && (s.queue.includes(id) || trial?.status === 'processing')
  const transcript = trial && dictationText(trial.segments)
  const keys = s.prefs.listen && s.permissions.hook && !s.permissions.shortcutsReserved
  const available = !s.dictationId && !s.active
  const start = async () => {
    const result = await run({ op: 'dictate' })
    if (typeof result !== 'string') return
    if (!mounted.current) {
      void call({ op: 'stopDictation', id: result })
      return
    }
    started.current = result
    setId(result)
  }
  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
      if (started.current) void call({ op: 'stopDictation', id: started.current })
    }
  }, [])
  useEffect(() => {
    if (!recording || !id) return
    const timer = setTimeout(() => void call({ op: 'stopDictation', id }), 15000)
    return () => clearTimeout(timer)
  }, [recording, id])
  return (
    <>
      <h3>
        {recording
          ? t('Говорите…', 'Listening…')
          : transcript
            ? t('Вот что получилось', 'Here’s what we heard')
            : t('Попробуйте продиктовать', 'Try dictating')}
      </h3>
      {recording ? (
        <p>
          {t(
            'Скажите короткую фразу и нажмите «Завершить». Через 15 секунд запись остановится сама.',
            'Say a short phrase and click Finish. Recording stops automatically after 15 seconds.',
          )}
        </p>
      ) : processing ? (
        <span className="guide-status" role="status">
          <Spinner size={16} />
          {t('Распознаём речь…', 'Transcribing…')}
        </span>
      ) : transcript ? (
        <p className="guide-output" role="status">
          {transcript}
        </p>
      ) : id ? (
        <p role="alert">
          {trial?.message
            ? translateMessage(trial.message)
            : t(
                'Мы не расслышали фразу. Проверьте микрофон и попробуйте ещё раз.',
                'We didn’t catch that. Check your microphone and try again.',
              )}
        </p>
      ) : (
        <p>
          {t(
            'Нажмите «Диктовать» и скажите, например, «Завтра встречаемся в десять». Текст появится здесь, запись сохранится в библиотеке.',
            'Click Dictate and say something like “Let’s meet tomorrow at ten.” The text will appear here and the recording will be saved in your library.',
          )}
        </p>
      )}
      {!recording && !processing && (
        <>
          {keys ? (
            <div className="guide-tip">
              <strong>{t('Как диктовать в другом приложении', 'How to dictate in another app')}</strong>
              <p>
                {t('Поставьте курсор в поле ввода. Удерживайте ', 'Click in a text field. Hold ')}
                <kbd>{shortcutLabel(s.prefs.hotkey, s.mac)}</kbd>
                {t(
                  ' и говорите. Отпустите клавиши и дождитесь текста.',
                  ' and speak. Release and wait for the text to appear.',
                )}
              </p>
            </div>
          ) : (
            <p className="guide-tip">
              {s.permissions.shortcutsReserved
                ? t(
                    'Сейчас горячие клавиши работают в основной Resona. Выйдите из неё, чтобы использовать их в Resona Test.',
                    'The regular Resona app is using the shortcuts. Quit it to use them in Resona Test.',
                  )
                : t(
                    'Для диктовки в других приложениях вернитесь к шагу «Клавиши». Пока можно диктовать здесь.',
                    'To type in other apps, go back to Shortcuts. You can still dictate here.',
                  )}
            </p>
          )}
          {s.prefs.dictationCleanup && (
            <small>
              {t(
                'Включена обработка текста у выбранного ИИ-провайдера.',
                'Your AI provider will also process the text.',
              )}
            </small>
          )}
          {!available && (
            <small>
              {t('Сначала завершите текущую запись.', 'Finish the current recording first.')}
            </small>
          )}
        </>
      )}
      <div className="guide-actions">
        {recording ? (
          <button
            type="button"
            className="primary"
            disabled={busy}
            onClick={() => void run({ op: 'stopDictation', id: id! })}
          >
            <Square size={13} fill="currentColor" />
            {t('Завершить', 'Finish')}
          </button>
        ) : (
          <>
            {!processing && (
              <button
                className={transcript ? 'secondary' : 'primary'}
                disabled={busy || !available}
                onClick={start}
              >
                <Mic size={15} />
                {id ? t('Повторить', 'Try again') : t('Диктовать', 'Dictate')}
              </button>
            )}
            <button className={transcript ? 'primary' : 'secondary'} disabled={busy} onClick={next}>
              {t('Готово', 'Done')}
            </button>
          </>
        )}
      </div>
    </>
  )
}
