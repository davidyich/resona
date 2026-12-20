import type { ReactNode } from 'react'
import { Check, Download, Trash2 } from 'lucide-react'
import type { Model, Preferences, Snapshot } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { Select } from './controls'
import { IconButton, Toggle, act, modelNames, modelSize } from './common'
import { ModelDownloadProgress } from './model-download-progress'
import { ModelInstallButton, ModelRemoveButton, type ModelRemoval } from './model-actions'

type Props = {
  readonly snapshot: Snapshot
  readonly draft: Preferences
  readonly patch: (preferences: Partial<Preferences>) => void
  readonly probe: (model: Model) => ReactNode
  readonly report: (model: Model) => ReactNode
  readonly remove: (model: ModelRemoval) => void
  readonly testing: boolean
}

export function VoiceFeatures({ snapshot: s, draft, patch, probe, report, remove, testing }: Props) {
  function model(id: 'silero' | 'sortformer', title: string, description: string) {
    const info = s.models.find((item) => item.id === id)
    const progress = s.downloads[id]
    const checked = id === 'silero' ? draft.silence : draft.separate
    return (
      <div className="voice-model">
        <div className="row">
          <span>
            <strong>{title}</strong>
            <small>
              {description}
              {(info?.borrowed || info?.detached) && t(' · Из Resona', ' · From Resona')}
            </small>
          </span>
          <div className="voice-model-controls">
            {progress != null ? (
              <ModelDownloadProgress
                compact
                fraction={progress}
                speed={s.downloadSpeeds?.[id]}
                label={modelNames[id]}
                cancel={act({ op: 'cancelInstall', id })}
              />
            ) : info?.installed ? (
              probe(id)
            ) : (
              <ModelInstallButton id={id} detached={info?.detached} />
            )}
            {info?.installed && (
              <Toggle
                label={title}
                checked={checked}
                onChange={(value) => patch(id === 'silero' ? { silence: value } : { separate: value })}
              />
            )}
            {info?.installed && progress == null && (
              <ModelRemoveButton
                info={info}
                disabled={testing || !!s.active || !!s.queue.length}
                remove={remove}
              />
            )}
          </div>
        </div>
        {report(id)}
      </div>
    )
  }

  return (
    <>
      <h2>{t('Дополнительные функции', 'Additional features')}</h2>
      <div className="group voice-features">
        {model(
          'sortformer',
          t('Голоса участников', 'Speaker separation'),
          t(
            'Sortformer отмечает смену голоса в системном звуке и файлах без нумерации участников.',
            'Sortformer detects voice changes in system audio and files without numbering speakers.',
          ),
        )}
        {model(
          'silero',
          t('Пропускать тишину', 'Skip silence'),
          t('Silero VAD разделяет речь по паузам.', 'Silero VAD splits speech at pauses.'),
        )}
        <div className="row">
          <span>
            <strong>{t('Напоминание о тишине', 'Silence reminder')}</strong>
            <small>
              {t(
                'Во время встречи, если на обеих дорожках тихо.',
                'During a meeting, when both tracks are quiet.',
              )}
            </small>
          </span>
          <Select
            aria-label={t('Напоминание о тишине', 'Silence reminder')}
            value={draft.quietMinutes}
            onChange={(e) => patch({ quietMinutes: +e.target.value })}
          >
            <option value={0}>{t('Выключено', 'Off')}</option>
            {[2, 5, 10, 15].map((minutes) => (
              <option key={minutes} value={minutes}>
                {t(`Через ${minutes} мин`, `After ${minutes} min`)}
              </option>
            ))}
          </Select>
        </div>
        {s.cuda && (
          <div className="row">
            <span>
              <strong>NVIDIA CUDA</strong>
              <small>
                {s.cuda.damaged
                  ? t(
                      'Удалите неполную загрузку и скачайте заново.',
                      'Remove the incomplete download and retry.',
                    )
                  : s.cuda.installed
                    ? t(
                        'Для встреч с GigaAM v4. Если CUDA недоступна, Resona попробует Vulkan.',
                        'For GigaAM v4 meetings. Resona tries Vulkan if CUDA is unavailable.',
                      )
                    : t(
                        'Ускорение GigaAM v4 для встреч на видеокартах NVIDIA. Понадобится 2 ГБ свободного места.',
                        'GigaAM v4 meeting acceleration for NVIDIA GPUs. Requires 2 GB of free space.',
                      )}
              </small>
            </span>
            {s.downloads.cuda != null ? (
              <ModelDownloadProgress
                fraction={s.downloads.cuda}
                speed={s.downloadSpeeds?.cuda}
                label="CUDA"
                compact
                cancel={act({ op: 'cancelInstall', id: 'cuda' })}
              />
            ) : s.cuda.installed || s.cuda.damaged ? (
              <div className="actions">
                {s.cuda.installed && (
                  <span className="good">
                    <Check size={14} />
                    {t('Установлено', 'Installed')}
                  </span>
                )}
                <IconButton label={t('Удалить CUDA', 'Remove CUDA')} onClick={() => remove('cuda')}>
                  <Trash2 size={15} />
                </IconButton>
              </div>
            ) : (
              <button className="secondary" onClick={act({ op: 'install', id: 'cuda' })}>
                <Download size={15} /> {t('Скачать', 'Download')} · {modelSize(s.cuda.bytes)}
              </button>
            )}
          </div>
        )}
      </div>
    </>
  )
}
