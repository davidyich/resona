import { useState } from 'react'
import { FolderOpen, Trash2 } from 'lucide-react'
import type { Snapshot } from '../desktop/domain'
import type { MeetingPerformance } from '../speech/backend'
import { eraseConfirmation, t, translateMessage, uiLanguage } from '../desktop/i18n'
import { Modal, act, call, toast, time } from './common'
import { Spinner } from './spinner'
import { Segments } from './controls'
import { rememberGuide } from './setup-guide'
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

function meetingHint(stats: MeetingPerformance) {
  const seconds = (ms: number) =>
    (ms / 1000).toLocaleString(uiLanguage(), { maximumFractionDigits: 2 }) + t(' с', ' s')
  const memory = Math.round(stats.peakWorkerRss / 1048576)
  return [
    stats.vadMs && t('Поиск речи', 'Speech detection') + ' · ' + seconds(stats.vadMs),
    stats.separationBackend &&
      t('Разделение голосов', 'Speaker separation') +
        ' (' +
        stats.separationBackend +
        ') · ' +
        seconds(stats.separationMs),
    t('Распознавание', 'Recognition') + ' · ' + seconds(stats.recognizeMs),
    t('Фрагментов одновременно', 'Peak parallel fragments') + ' · ' + stats.parallel,
    t('Суммарно по фрагментам', 'Totals across fragments'),
    t('Кодирование', 'Encoding') + ' · ' + seconds(stats.encodeMs),
    t('Декодирование', 'Decoding') + ' · ' + seconds(stats.decodeMs),
    t(`Память распознавания до ${memory} МиБ`, `Recognizer memory up to ${memory} MiB`),
    t('Этапы могут идти параллельно.', 'Stages can overlap.'),
  ]
    .filter(Boolean)
    .join('\n')
}

export function TestWorkspace({ s, dirty }: { s: Snapshot; dirty: boolean }) {
  const active = s.originalLibrary ? 'original' : 'test'
  const [selected, select] = useState<'test' | 'original'>(active)
  const [pending, setPending] = useState(false)
  const [confirm, setConfirm] = useState<'onboarding' | 'resetAccess'>()
  const blocked = working(s) || pending || dirty
  const original = selected === 'original'
  const refresh = original && selected === active
  const archive = s.originalArchive
  const stats = s.lastMeetingPerformance
  const label = t('Библиотека в Resona Test', 'Library in Resona Test')
  async function open() {
    if (blocked) return
    setPending(true)
    if (!(await call<boolean>({ op: 'switchWorkspace', preview: original }))) setPending(false)
  }
  async function restart() {
    if (!confirm || blocked || s.originalLibrary) return
    setPending(true)
    if (confirm === 'onboarding') rememberGuide(undefined, false)
    if (!(await call<boolean>({ op: 'testWorkspace', action: confirm, confirmed: true })))
      setPending(false)
  }
  return (
    <>
      {stats && (
        <div className="group">
          <div className="row">
            <span>
              <strong>{t('Последняя расшифровка GigaAM v4', 'Last GigaAM v4 transcription')}</strong>
              <small>
                {stats.devices.join(' → ')}
                {stats.fallback && (
                  <>
                    <br />
                    {stats.fallback === 'cuda'
                      ? t('CUDA недоступна', 'CUDA unavailable')
                      : t('Использован резервный режим', 'Fallback used')}
                  </>
                )}
              </small>
            </span>
            <span className="meeting-stats" tabIndex={0} data-hint={meetingHint(stats)}>
              {time(stats.durationMs)} {t('за', 'in')}{' '}
              {(stats.elapsedMs / 1000).toLocaleString(uiLanguage(), { maximumFractionDigits: 2 })}{' '}
              {t('с', 's')}
            </span>
          </div>
        </div>
      )}
      <h2>{label}</h2>
      <div className="group test-workspace">
        <div className="row">
          <Segments
            label={label}
            value={selected}
            onChange={select}
            options={[
              { id: 'test', label: t('Тестовая', 'Test') },
              { id: 'original', label: t('Основная', 'Original') },
            ]}
            disabled={pending}
          />
          {(refresh || selected !== active) && (
            <button className="secondary" disabled={blocked} onClick={open}>
              {pending ? <Spinner /> : null}
              {refresh ? t('Обновить', 'Refresh') : t('Открыть', 'Open')}
            </button>
          )}
        </div>
        <p className="hint">
          {dirty
            ? t(
                'Сначала сохраните или отмените изменения настроек.',
                'Save or discard your settings changes first.',
              )
            : working(s)
              ? t(
                  'Дождитесь окончания записи и обработки.',
                  'Wait for recording and processing to finish.',
                )
              : original
                ? s.previewLibrary && !s.permissions.shortcutsReserved
                  ? t(
                      'Правки остаются в Test. Нажмите «Обновить», чтобы открыть основную библиотеку с полным доступом.',
                      'Edits stay in Test. Click Refresh to open the original library with full access.',
                    )
                  : s.permissions.shortcutsReserved
                    ? t(
                        'Обычная Resona использует библиотеку. Правки останутся в Test, синхронизация отключена. Для полного доступа закройте Resona через меню в трее.',
                        'Resona is using the library. Edits stay in Test and sync is off. Quit the regular app from the tray for full access.',
                      )
                    : t(
                        'Полный доступ к записям, настройкам, ключам ИИ и синхронизации. Все изменения сохраняются в основной библиотеке.',
                        'Full access to recordings, settings, AI keys and sync. Changes are saved in the original library.',
                      )
                : t(
                    'У тестовой версии своя папка записей и свои настройки.',
                    'The test app has its own recordings folder and settings.',
                  )}
        </p>
      </div>
      <h2>{t('Первый запуск и доступы', 'First launch and access')}</h2>
      <div className="group">
        <div className="row">
          <span>{t('Снова пройти первый запуск', 'Run first-time setup again')}</span>
          <button
            className="secondary"
            disabled={blocked || s.originalLibrary}
            onClick={() => setConfirm('onboarding')}
          >
            {t('Открыть онбординг', 'Open onboarding')}
          </button>
        </div>
        <div className="row">
          <span>{t('Сбросить доступы Resona Test', 'Reset Resona Test access')}</span>
          <button
            className="secondary"
            disabled={blocked || s.originalLibrary}
            onClick={() => setConfirm('resetAccess')}
          >
            {t('Сбросить', 'Reset')}
          </button>
        </div>
        {s.originalLibrary && (
          <p className="hint">
            {t(
              'Для этих действий откройте тестовую библиотеку.',
              'Open the test library to use these actions.',
            )}
          </p>
        )}
      </div>
      {confirm && (
        <Modal
          title={
            confirm === 'onboarding'
              ? t('Повторить первый запуск?', 'Run first-time setup again?')
              : t('Сбросить доступы?', 'Reset access?')
          }
          close={() => {
            if (!pending) setConfirm(undefined)
          }}
        >
          <p>
            {confirm === 'onboarding'
              ? t(
                  'Resona Test перезапустится и откроет экран выбора функций. Записи и модели сохранятся.',
                  'Resona Test will restart and open feature selection. Recordings and models are kept.',
                )
              : s.mac
                ? t(
                    'Resona Test удалит свой токен обновлений, сбросит системные разрешения приложения и перезапустится.',
                    'Resona Test will remove its update token, reset its system permissions, and restart.',
                  )
                : t(
                    'Resona Test удалит свой токен обновлений и перезапустится. Системными разрешениями управляет Windows.',
                    'Resona Test will remove its update token and restart. Windows manages system permissions.',
                  )}
          </p>
          <div className="actions">
            <button className="secondary" disabled={pending} onClick={() => setConfirm(undefined)}>
              {t('Отменить', 'Cancel')}
            </button>
            <button
              className={'primary' + (confirm === 'resetAccess' ? ' danger' : '')}
              disabled={pending}
              onClick={() => void restart()}
            >
              {confirm === 'onboarding'
                ? t('Перезапустить', 'Restart')
                : t('Сбросить и перезапустить', 'Reset and restart')}
            </button>
          </div>
        </Modal>
      )}
      {s.previewLibrary && archive && (
        <>
          <h2>{t('Защита и синхронизация', 'Protection and sync')}</h2>
          <div className="group">
            <div className="row">
              <strong>{t('Основная библиотека', 'Original library')}</strong>
              <span>
                {s.libraryProtection === 'plain'
                  ? t('Без шифрования', 'Unencrypted')
                  : t('Зашифрована', 'Encrypted')}
              </span>
            </div>
            <div className="row">
              <span>
                <strong>{s.prefs.syncProvider === 'cloudflare' ? 'Cloudflare' : 'GitHub'}</strong>
                {archive.connected && (
                  <small>
                    {archive.encrypted
                      ? t('Архив зашифрован', 'Encrypted archive')
                      : t('Архив без шифрования', 'Unencrypted archive')}{' '}
                    · {archive.autoSync ? t('Автоматически', 'Automatic') : t('Вручную', 'Manual')}
                  </small>
                )}
              </span>
              <span className="library-path">
                {archive.connected ? archive.repo : t('Не подключён', 'Not connected')}
              </span>
            </div>
          </div>
        </>
      )}
    </>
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
      <h2>
        {s.originalLibrary
          ? t('Папка основной Resona', 'Original Resona folder')
          : t('Папка библиотеки', 'Library folder')}
      </h2>
      <div className="group library-folder">
        <div className="row">
          <span>
            <strong className="library-path" dir="auto">
              {s.libraryPath}
            </strong>
            <small>
              {s.previewLibrary
                ? t('Исходные файлы доступны только для чтения.', 'Original files are read-only.')
                : s.libraryProtection === 'plain'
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
            {!s.originalLibrary && (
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
            )}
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
  const disabled = working(s) || testing || cleaning || !!(s.testBuild && s.originalLibrary)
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
            <>
              <div className="erase-library">
                <p>
                  {t(
                    'Resona удалит библиотеку, настройки, ключи и модели с этого устройства, затем откроет начальную настройку.',
                    'Resona will permanently delete your library, settings, keys and models from this device, then open first-time setup.',
                  )}
                </p>
                <div className="erase-location">
                  <strong>{t('Папка библиотеки', 'Library folder')}</strong>
                  <span className="library-path" dir="auto">
                    {s.libraryPath}
                  </span>
                  <small>
                    {t(
                      'Архив на сервере и исходные файлы импорта сохранятся.',
                      'Your remote archive and original imported files will stay.',
                    )}
                  </small>
                </div>
              </div>
              <div className="erase-confirmation">
                <label htmlFor="erase-confirmation">
                  {t('Введите фразу для подтверждения', 'Enter the confirmation phrase')}
                </label>
                <strong className="erase-phrase" id="erase-phrase">
                  {phrase}
                </strong>
                <input
                  id="erase-confirmation"
                  aria-describedby="erase-phrase"
                  value={confirmation}
                  onChange={(e) => type(e.target.value)}
                  disabled={cleaning}
                  autoComplete="off"
                  autoCorrect="off"
                  spellCheck={false}
                  data-initial-field
                />
              </div>
            </>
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
