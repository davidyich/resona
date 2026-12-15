import { useState } from 'react'
import { FolderOpen, Trash2 } from 'lucide-react'
import type { Snapshot } from '../desktop/domain'
import { eraseConfirmation, t, translateMessage } from '../desktop/i18n'
import { Modal, act, call, toast } from './common'
import { Spinner } from './spinner'
import './library-settings.css'

function working(s: Snapshot) {
  return !!(
    s.active ||
    s.queue.length ||
    s.analyzing.length ||
    s.summarizing ||
    s.syncing ||
    Object.keys(s.downloads).length ||
    (s.imports && !['stopped', 'complete'].includes(s.imports.phase))
  )
}

export function LibraryFolder({ s }: { s: Snapshot }) {
  const [destination, select] = useState('')
  const [moving, setMoving] = useState(false)
  const [error, fail] = useState('')
  const close = () => {
    if (!moving) select('')
  }
  async function move() {
    if (moving) return
    setMoving(true)
    fail('')
    const result = await call<{ cleaned: boolean }>({ op: 'moveLibrary', destination }, fail)
    setMoving(false)
    if (!result) return
    select('')
    toast(
      result.cleaned
        ? t('Библиотека перенесена', 'Library moved')
        : t(
            'Библиотека перенесена. В прежней папке остались копии некоторых файлов.',
            'Library moved. Copies of some files remain in the original folder.',
          ),
    )
  }
  return (
    <>
      <h2>{t('Папка библиотеки', 'Library folder')}</h2>
      <div className="group library-folder">
        <div className="row">
          <span>
            <strong className="library-path" dir="auto">
              {s.libraryPath}
            </strong>
            <small>
              {s.libraryProtection === 'plain'
                ? t(
                    'Аудио в FLAC и расшифровки в TXT можно открыть вне Resona.',
                    'Open FLAC audio and TXT transcripts in other apps.',
                  )
                : t(
                    'Аудио и тексты зашифрованы. Открывайте их в Resona.',
                    'Audio and text are encrypted. Open them in Resona.',
                  )}
            </small>
            {s.transcriptError && (
              <small role="alert" className="failed">
                {t(
                  'Часть TXT-файлов не удалось обновить. Проверьте права на папку и файлы с именем transcript.txt. Оригиналы доступны в Resona.',
                  'Some TXT copies could not be updated. Check folder permissions and existing transcript.txt files. The originals are available in Resona.',
                )}
              </small>
            )}
          </span>
          <div className="folder-actions">
            <button type="button" className="secondary" onClick={act({ op: 'openLibraryFolder' })}>
              <FolderOpen size={15} />
              {t('Открыть', 'Open')}
            </button>
            <button
              type="button"
              className="secondary"
              disabled={moving || working(s)}
              onClick={async () => {
                const folder = await call<string>({ op: 'chooseLibraryFolder' })
                if (folder) {
                  fail('')
                  select(folder)
                }
              }}
            >
              {t('Изменить…', 'Change…')}
            </button>
          </div>
        </div>
      </div>
      {destination && (
        <Modal title={t('Перенести библиотеку?', 'Move library?')} close={close}>
          <p className="hint">{t('Новая папка', 'New folder')}</p>
          <strong className="library-path" dir="auto">
            {destination}
          </strong>
          <p className="hint">
            {t(
              'Resona перенесёт записи, тексты и настройки вместе с ключами. Шифрование не изменится. Остальные файлы останутся на месте.',
              'Resona will move recordings, text, settings and keys. Encryption stays the same. Other files stay where they are.',
            )}
          </p>
          {s.libraryProtection === 'plain' && (
            <p className="hint">
              {t(
                'Если папка синхронизируется с облаком, туда попадут и незашифрованные данные.',
                'If this folder syncs to the cloud, your unencrypted data will sync too.',
              )}
            </p>
          )}
          {error && (
            <p className="failed" role="alert">
              {translateMessage(error)}
            </p>
          )}
          <div className="actions">
            <button className="secondary" disabled={moving} onClick={close}>
              {t('Отмена', 'Cancel')}
            </button>
            <button type="button" className="primary" disabled={moving || working(s)} onClick={move}>
              {moving && <Spinner size={15} />}
              {moving ? t('Переносим…', 'Moving…') : t('Перенести', 'Move')}
            </button>
          </div>
        </Modal>
      )}
    </>
  )
}

type Cleanup = 'models' | 'application' | 'erase'
export function DataRemoval({ s, testing }: { s: Snapshot; testing: boolean }) {
  const [action, choose] = useState<Cleanup>()
  const [confirmation, type] = useState('')
  const [cleaning, setCleaning] = useState(false)
  const [error, fail] = useState('')
  const erase = action === 'erase'
  const disabled = working(s) || testing || cleaning
  const phrase = eraseConfirmation()
  const confirmed = !erase || confirmation === phrase
  function close() {
    if (cleaning) return
    choose(undefined)
    type('')
    fail('')
  }
  async function apply() {
    if (!action || disabled || !confirmed) return
    setCleaning(true)
    fail('')
    const ok = await call<boolean | { cleaned: boolean }>(
      erase
        ? { op: 'eraseData', confirmation }
        : { op: 'cleanupModels', uninstall: action === 'application' },
      fail,
    )
    if (ok && action === 'models') {
      close()
      toast(t('Модели перемещены в корзину', 'Models moved to trash'))
    }
    if (!ok || action === 'models') setCleaning(false)
  }
  const title = t('Стереть все данные', 'Erase all data')
  return (
    <>
      <h2>{t('Удаление данных', 'Delete data')}</h2>
      <div className="group data-removal">
        <div className="row">
          <span>
            <strong>{t('Загруженные модели', 'Downloaded models')}</strong>
            <small>{t('Записи и тексты сохранятся.', 'Recordings and transcripts will stay.')}</small>
          </span>
          <button
            className="secondary danger"
            disabled={disabled || !s.models.some((m) => m.id !== 'openai' && m.installed)}
            onClick={() => choose('models')}
          >
            <Trash2 size={15} />
            {t('Удалить все', 'Remove all')}
          </button>
        </div>
        {(s.canUninstall || !s.mac) && (
          <div className="row">
            <span>
              <strong>{t('Удаление приложения', 'Uninstall application')}</strong>
              <small>
                {t(
                  'Папка библиотеки и её шифрование сохранятся.',
                  'The library folder and its encryption will be preserved.',
                )}
              </small>
            </span>
            {s.mac ? (
              <button
                className="secondary danger"
                disabled={disabled}
                onClick={() => choose('application')}
              >
                {t('Удалить Resona и модели', 'Remove Resona and models')}
              </button>
            ) : (
              <button className="secondary" disabled={disabled} onClick={act({ op: 'windowsApps' })}>
                {t('Приложения Windows', 'Windows apps')}
              </button>
            )}
          </div>
        )}
        <div className="row">
          <span>
            <strong>{t('Сброс Resona', 'Reset Resona')}</strong>
            <small>
              {t(
                'Удалит библиотеку, настройки и модели с этого устройства.',
                'Removes the library, settings and models from this device.',
              )}
            </small>
          </span>
          <button className="secondary danger" disabled={disabled} onClick={() => choose('erase')}>
            {title}
          </button>
        </div>
      </div>
      {action && (
        <Modal
          title={
            erase
              ? t('Стереть все данные?', 'Erase all data?')
              : action === 'application'
                ? t('Удалить Resona и модели?', 'Remove Resona and models?')
                : t('Удалить все модели?', 'Remove all models?')
          }
          close={close}
        >
          {erase ? (
            <div className="erase-library">
              <p className="hint">
                {t(
                  'Записи, расшифровки, объекты, настройки, ключи и модели будут удалены безвозвратно. Resona перезапустится с начальной настройкой.',
                  'Recordings, transcripts, objects, settings, keys and models will be permanently deleted. Resona will restart with first-time setup.',
                )}
              </p>
              <strong className="library-path" dir="auto">
                {s.libraryPath}
              </strong>
              <p className="hint">
                {t(
                  'Архив GitHub и исходные файлы импорта сохранятся.',
                  'Your GitHub archive and original imported files will stay.',
                )}
              </p>
              <label htmlFor="erase-confirmation">
                {t(
                  'Для подтверждения введите или вставьте фразу',
                  'To confirm, type or paste the phrase',
                )}
              </label>
              <strong className="erase-phrase">{phrase}</strong>
              <input
                id="erase-confirmation"
                value={confirmation}
                onChange={(e) => type(e.target.value)}
                disabled={cleaning}
                autoComplete="off"
                autoCorrect="off"
                spellCheck={false}
                data-initial-field
              />
            </div>
          ) : (
            <p className="hint">
              {action === 'application'
                ? t(
                    'Resona и загруженные модели перейдут в корзину. Приложение закроется. Записи, тексты и настройки сохранятся.',
                    'Resona and downloaded models will move to the trash. The app will close. Recordings, transcripts and settings will stay.',
                  )
                : t(
                    'Загруженные модели перейдут в корзину. Записи и тексты сохранятся. Модели можно скачать снова.',
                    'Downloaded models will move to the trash. Recordings and transcripts will stay. You can download models again.',
                  )}
            </p>
          )}
          {error && (
            <p className="failed" role="alert">
              {translateMessage(error)}
            </p>
          )}
          <div className="actions">
            <button type="button" className="secondary" disabled={cleaning} onClick={close}>
              {t('Отмена', 'Cancel')}
            </button>
            <button
              type="button"
              className="primary danger"
              disabled={disabled || !confirmed}
              onClick={apply}
            >
              {cleaning ? <Spinner size={15} /> : <Trash2 size={15} />}
              {erase ? title : t('В корзину', 'Move to trash')}
            </button>
          </div>
        </Modal>
      )}
    </>
  )
}
