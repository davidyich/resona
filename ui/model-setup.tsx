import { useRef, useState } from 'react'
import { Check, Download } from 'lucide-react'
import { t } from '../desktop/i18n'
import type { Model, Preferences, Snapshot } from '../desktop/domain'
import { Select } from './controls'
import { Toggle, Wave, call, modelNames, modelSize } from './common'
import { AppLocation } from './settings'
import { ModelDownloadProgress } from './model-download-progress'

type Dictation = Preferences['dictation']
type Batch = { id: Model; complete: number; total: number }

export function ModelSetup({ s }: { s: Snapshot }) {
  const info = (id: Model) => s.models.find((m) => m.id === id)!
  // Finding a file on disk does not opt a user into automatic transcription.
  const [whisper, chooseWhisper] = useState(
    s.prefs.meeting === 'whisper' && s.prefs.autoTranscribe && info('whisper').installed,
  )
  const [silence, chooseSilence] = useState(s.prefs.silence)
  const [separate, chooseSeparation] = useState(s.prefs.separate && info('sortformer').installed)
  const [dictation, chooseDictation] = useState<Dictation | ''>(() =>
    !info(s.prefs.dictation).installed && info('gigaam4').installed ? 'gigaam4' : s.prefs.dictation,
  )
  const [batch, setBatch] = useState<Batch>()
  const [saving, setSaving] = useState(false)
  const [failed, setFailed] = useState<Model>()
  const [stopping, setStopping] = useState(false)
  const canceled = useRef(false)
  const selected: Model[] = []
  if (silence) selected.push('silero')
  if (dictation) selected.push(dictation)
  if (whisper) selected.push('whisper')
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
          ...(!skip && s.prefs.meeting === 'whisper' && { autoTranscribe: whisper }),
          ...(!skip && {
            silence,
            separate,
            ...(whisper && { meeting: 'whisper', autoTranscribe: true }),
            ...(dictation && { dictation }),
            ...(dictation === 'gigaam' && s.prefs.language === 'en' && { language: 'auto' }),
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
  function label(id: Model) {
    const model = info(id)
    return (
      <small>
        {modelNames[id]} ·{' '}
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
        {s.outsideApplications && <AppLocation disabled={busy} />}
        {row(
          'whisper',
          t('Авторасшифровка встреч и заметок', 'Auto-transcribe meetings and notes'),
          whisper,
          chooseWhisper,
        )}
        <div className="row">
          <span>
            <strong>{t('Диктовка', 'Dictation')}</strong>
            {dictation ? (
              <small>
                {info(dictation).installed ? (
                  <span className="on-device">
                    <Check size={13} />
                    {t('Уже на диске', 'Already on disk')} · {modelSize(info(dictation).bytes)}
                  </span>
                ) : (
                  modelSize(info(dictation).bytes)
                )}
              </small>
            ) : null}
          </span>
          <Select
            disabled={busy}
            aria-label={t('Модель диктовки', 'Dictation model')}
            value={dictation}
            onChange={(event) => {
              setFailed(undefined)
              chooseDictation(event.target.value as Dictation | '')
            }}
          >
            <option value="parakeet">Parakeet Ultra</option>
            <option value="gigaam4">GigaAM v4</option>
            <option value="gigaam">GigaAM v3</option>
            <option value="">{t('Выбрать позже', 'Choose later')}</option>
          </Select>
        </div>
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
