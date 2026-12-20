import { dictationChoices, modelRating, meetingChoices } from './model-accuracy'
import { useRef, useState } from 'react'
import { Check, Download } from 'lucide-react'
import { t } from '../desktop/i18n'
import type { Model, Preferences, Snapshot } from '../desktop/domain'
import { meetingModels } from '../speech/types'
import { Select } from './controls'
import { Toggle, Wave, call, modelNames, modelSize } from './common'
import { ModelDownloadProgress } from './model-download-progress'

type Meeting = (typeof meetingModels)[number]
type Dictation = Preferences['dictation']
type Batch = { id: Model; complete: number; total: number }

export function ModelSetup({ s }: { s: Snapshot }) {
  const info = (id: Model) => s.models.find((m) => m.id === id)!
  // Finding a file on disk does not opt a user into automatic transcription.
  const [meeting, chooseMeeting] = useState<Meeting | ''>(
    s.prefs.meeting !== 'openai' &&
      s.prefs.meeting !== 'gigaam' &&
      s.prefs.autoTranscribe &&
      info(s.prefs.meeting).installed
      ? s.prefs.meeting
      : '',
  )
  const [silence, chooseSilence] = useState(s.prefs.silence)
  const [separate, chooseSeparation] = useState(s.prefs.separate && info('sortformer').installed)
  const [pickedDictation, chooseDictation] = useState<Dictation | ''>()
  const dictation = pickedDictation ?? (s.prefs.dictation === 'gigaam' ? '' : s.prefs.dictation)
  const [batch, setBatch] = useState<Batch>()
  const [saving, setSaving] = useState(false)
  const [failed, setFailed] = useState<Model>()
  const [stopping, setStopping] = useState(false)
  const canceled = useRef(false)
  const selected: Model[] = []
  if (silence) selected.push('silero')
  if (dictation) selected.push(dictation)
  if (meeting && meeting !== dictation) selected.push(meeting)
  if (separate) selected.push('sortformer')
  const missing = selected.map(info).filter((m) => !m.installed)
  const total = missing.reduce((sum, m) => sum + m.bytes, 0)
  const busy = !!batch || saving
  const fraction = batch
    ? (batch.complete +
        (s.downloads[batch.id] ?? (info(batch.id).installed ? 1 : 0)) * info(batch.id).bytes) /
      batch.total
    : 0

  async function finish(skip: boolean) {
    if (busy) return
    canceled.current = false
    setFailed(undefined)
    try {
      if (!skip) {
        let complete = 0
        for (const { id, bytes } of missing) {
          setBatch({ id, complete, total })
          const installed = await call<boolean>({ op: 'install', id })
          if (canceled.current) return
          if (!installed) {
            setFailed(id)
            return
          }
          complete += bytes
        }
      }
      setSaving(true)
      setBatch(undefined)
      await call({
        op: 'settings',
        prefs: {
          modelsReviewed: true,
          ...(!skip && s.prefs.meeting !== 'openai' && { autoTranscribe: !!meeting }),
          ...(!skip && {
            silence,
            separate,
            ...(meeting && { meeting, meetingChosen: true, autoTranscribe: true }),
            ...(dictation && { dictation }),
            ...(pickedDictation && { dictationChosen: true }),
          }),
        },
      })
    } finally {
      setBatch(undefined)
      setStopping(false)
      setSaving(false)
    }
  }
  function stop() {
    if (!batch) return
    canceled.current = true
    setStopping(true)
    void call({ op: 'cancelInstall', id: batch.id })
  }
  function label(id: Model, includeName = true) {
    const model = info(id)
    return (
      <small>
        {includeName && modelNames[id] + ' · '}
        {model.installed ? (
          <span className="on-device">
            <Check size={13} />
            {t('Уже на диске', 'Already on disk')} · {modelSize(model.bytes)}
          </span>
        ) : (
          modelSize(model.bytes)
        )}
      </small>
    )
  }
  function picker<T extends Meeting | Dictation>(
    title: string,
    name: string,
    choices: readonly T[],
    value: T | '',
    change: (id: T | '') => void,
  ) {
    return (
      <div className="row">
        <span>
          <strong>{title}</strong>
          {value ? (
            label(value, false)
          ) : (
            <small>
              {t('Рекомендуем', 'Recommended')} · {modelNames[choices[0]]}
            </small>
          )}
        </span>
        <Select
          disabled={busy}
          aria-label={name}
          value={value}
          optionDetail={(id) => modelRating(id, s.prefs)}
          onChange={(event) => {
            setFailed(undefined)
            change(event.target.value as T | '')
          }}
        >
          <option value="">{t('Выбрать позже', 'Choose later')}</option>
          {choices.map((id) => (
            <option value={id} key={id}>
              {modelNames[id]}
            </option>
          ))}
        </Select>
      </div>
    )
  }
  function row(id: Model, name: string, value: boolean, update: (next: boolean) => void) {
    return (
      <div className="row">
        <span>
          <strong>{name}</strong>
          {label(id)}
        </span>
        <Toggle
          checked={value}
          onChange={(v) => {
            setFailed(undefined)
            update(v)
          }}
          disabled={busy}
          label={modelNames[id]}
        />
      </div>
    )
  }
  return (
    <div className="welcome model-setup">
      <Wave large />
      <h1>{t('Модели речи', 'Speech models')}</h1>
      <p>
        {t(
          'Выберите функции. Модели скачаются после подтверждения.',
          'Choose features. Models download after you confirm.',
        )}
      </p>
      <div className="group">
        {picker(
          t('Авторасшифровка встреч и заметок', 'Auto-transcribe meetings and notes'),
          t('Модель расшифровки', 'Transcription model'),
          meetingChoices(s.prefs),
          meeting,
          chooseMeeting,
        )}
        {picker(
          t('Диктовка', 'Dictation'),
          t('Модель диктовки', 'Dictation model'),
          dictationChoices(s.prefs),
          dictation,
          chooseDictation,
        )}
        {row('silero', t('Пропускать тишину', 'Skip silence'), silence, chooseSilence)}
        {row(
          'sortformer',
          t('Разделять реплики', 'Detect speaker changes'),
          separate,
          chooseSeparation,
        )}
      </div>
      {failed && (
        <p className="failed hint" role="alert">
          {t('Не удалось скачать ', 'Could not download ')}
          {modelNames[failed]}
        </p>
      )}
      {batch ? (
        <ModelDownloadProgress
          fraction={fraction}
          speed={s.downloadSpeeds?.[batch.id]}
          label={modelNames[batch.id]}
          cancel={stop}
          stopping={stopping}
        />
      ) : (
        <>
          <button className="primary big" disabled={saving} onClick={() => void finish(false)}>
            {total ? (
              <>
                <Download />
                {failed ? t('Повторить', 'Retry') : t('Скачать', 'Download')} · {modelSize(total)}
              </>
            ) : (
              t('Продолжить', 'Continue')
            )}
          </button>
          <button className="quiet" disabled={saving} onClick={() => void finish(true)}>
            {t('Пропустить', 'Skip')}
          </button>
        </>
      )}
    </div>
  )
}
