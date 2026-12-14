import { Spinner } from './spinner'
import { useEffect, useState } from 'react'
import { ArrowUpRight, CheckCircle2, ChevronDown, Download, RefreshCw } from 'lucide-react'
import type { Command, SupportPage, UpdateState } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { Modal, call, modelSize } from './common'
import './support.css'

type Action = Extract<Command, { op: 'updates' }>['action']
type Props = { page: SupportPage; mac: boolean; open: (page?: SupportPage) => void }

function Help({ mac, version, check }: { mac: boolean; version: string; check: () => void }) {
  const topics = [
    [
      t('Запись и микрофон', 'Recording and microphone'),
      t(
        'Внизу меню выберите «Встреча» и нажмите на значок звуковой волны. Выберите приложения и микрофон или отключите его для встречи. Для записи только голоса выберите «Заметка».',
        'Choose Meeting at the bottom of the sidebar and use the waveform button to select apps and a microphone, or turn the microphone off for meetings. Choose Note for your voice alone.',
      ),
    ],
    [
      t('Как проверить звук', 'How to test audio'),
      t(
        'Включите музыку, откройте «Настройки → Клавиши и доступ», нажмите «Проверить звук» и говорите. «Тишина» означает, что во время проверки от источника не поступил сигнал.',
        'Start playing music. In Settings → Shortcuts & access, click Check audio and speak. Silent means that no signal was detected during the test.',
      ),
    ],
    [
      t('Диктовка и названия', 'Dictation and spelling'),
      t(
        'В «Настройки → Клавиши и доступ» задайте сочетания для удержания и диктовки без рук. Нажмите на диктовку, чтобы скопировать текст. Варианты произношения добавляются в «Словаре».',
        'Set hold and hands-free shortcuts in Settings → Shortcuts & access. Click a dictation to copy its text. Add pronunciations in Dictionary.',
      ),
    ],
    [
      t('Предложения после анализа', 'Suggestions after analysis'),
      t(
        'Откройте во встрече «Объекты» или «Задачи». Отметьте предложения и нажмите «Добавить» или «Отклонить». Остальные можно разобрать позже.',
        'Open Objects or Tasks in the meeting. Select suggestions and choose Add or Reject. The rest stay available for later.',
      ),
    ],
    [
      t('Данные и синхронизация', 'Data and sync'),
      t(
        'Новые библиотеки хранятся без шифрования. Включите шифрование в «Настройки → Данные» и сохраните созданный пароль в менеджере паролей. Для обмена между устройствами подключите отдельный приватный репозиторий в «Настройки → Синхронизация». Сохраните ключ шифрования в менеджере паролей.',
        'New libraries are unencrypted. Turn on encryption under Settings → Data and save the generated password in your password manager. To sync devices, connect a separate private repository in Settings → Sync. Keep your encryption key in a password manager.',
      ),
    ],
    [
      t('Обновления', 'Updates'),
      t(
        'Resona проверяет публичные выпуски на GitHub по вашему запросу. Вход не нужен. Записи и ключи остаются на устройстве.',
        'Resona checks public GitHub releases on request. No sign-in is required. Recordings and keys stay on your device.',
      ),
    ],
  ]
  return (
    <>
      <div className="support-topics">
        {topics.map(([title, copy]) => (
          <details name="help" key={title}>
            <summary>
              {title}
              <ChevronDown size={15} />
            </summary>
            <p>{copy}</p>
          </details>
        ))}
      </div>
      <div className="support-links">
        <button onClick={() => void call({ op: 'guide', doc: 'GUIDE' })}>
          {t('Руководство', 'Guide')} <ArrowUpRight size={14} />
        </button>
        <button onClick={() => void call({ op: 'guide', doc: 'INSTALL' })}>
          {t('Установка', 'Installation')} <ArrowUpRight size={14} />
        </button>
      </div>
      <div className="support-version">
        <span>
          Resona {version} · {mac ? 'macOS' : 'Windows'}
        </span>
        <button className="secondary" onClick={check}>
          <RefreshCw size={15} />
          {t('Проверить обновления', 'Check for updates')}
        </button>
      </div>
    </>
  )
}

export function Support({ page, mac, open }: Props) {
  const [state, set] = useState<UpdateState>({ installed: '', phase: 'idle' })
  const [error, fail] = useState('')
  function run(action: Action) {
    fail('')
    void call({ op: 'updates', action }, fail)
  }
  useEffect(() => {
    let active = true
    const off = window.resona.onUpdates(set)
    void call<UpdateState>({ op: 'updates', action: 'status' }, fail).then((status) => {
      if (!active || !status) return
      set(status)
      if (page === 'updates' && ['idle', 'current', 'error'].includes(status.phase))
        void call({ op: 'updates', action: 'check' }, fail)
    })
    return () => {
      active = false
      off()
    }
  }, [page])
  useEffect(
    () => () => {
      void call({ op: 'updates', action: 'forget' })
    },
    [],
  )
  const { phase, latest, installed, preview, notes, issue, bytes, percent = 0 } = state
  const working = phase === 'checking' || phase === 'downloading' || phase === 'verifying'
  const ready = phase === 'ready'
  const zip = state.name?.endsWith('.zip')
  const close = () => open()
  if (page === 'help')
    return (
      <Modal title={t('Помощь по Resona', 'Resona help')} close={close}>
        <div className="support">
          <Help mac={mac} version={installed} check={() => open('updates')} />
        </div>
      </Modal>
    )
  const issues = {
    access: t(
      'Выпуски GitHub сейчас недоступны. Повторите позже или откройте страницу выпусков.',
      'GitHub releases are unavailable. Try again later or open the releases page.',
    ),
    network: t(
      'Не удалось связаться с GitHub. Проверьте подключение.',
      'Could not reach GitHub. Check your connection.',
    ),
    package: t(
      'В выпуске нет подходящего пакета с контрольной суммой.',
      'No compatible package with a checksum in this release.',
    ),
    checksum: t(
      'Файл не прошёл проверку. Скачайте его заново.',
      'File verification failed. Download the package again.',
    ),
    disk: t(
      'Не удалось сохранить файл. Проверьте свободное место и доступ к «Загрузкам».',
      'Could not save the file. Check free space and access to Downloads.',
    ),
  }
  const heading = {
    idle: t('Версия Resona', 'Resona version'),
    checking: t('Проверяем GitHub…', 'Checking GitHub…'),
    current: t('Обновлений нет', 'Up to date'),
    available: t('Доступна Resona ', 'Resona available · ') + latest,
    downloading: t('Загрузка', 'Downloading') + ' · ' + percent + '%',
    verifying: t('Проверяем файл…', 'Verifying file…'),
    ready: t('Пакет проверен', 'Package verified'),
    error: t('Проверка не завершена', 'Check incomplete'),
  }
  const instruction = mac
    ? t(
        'Resona закроется. В открывшемся образе перетащите приложение в «Программы» и подтвердите замену.',
        'Resona will quit. Drag the app from the disk image to Applications and confirm replacement.',
      )
    : zip
      ? t(
          'Resona закроется. Распакуйте архив в новую папку и запустите Resona.exe.',
          'Resona will quit. Extract the archive to a new folder and run Resona.exe.',
        )
      : t(
          'Resona закроется. Завершите установку в открывшемся окне.',
          'Resona will quit. Follow the installer to finish the update.',
        )
  return (
    <Modal title={t('Обновления', 'Updates')} close={close}>
      <div className="support update-view">
        <div className="update-summary" role="status">
          {working ? <Spinner /> : ready || phase === 'current' ? <CheckCircle2 /> : <Download />}
          <div>
            <strong>{heading[phase]}</strong>
            <p>
              {t('Установлена', 'Installed')} {installed}
              {preview && t(' · Предварительный выпуск', ' · Preview release')}
            </p>
          </div>
        </div>
        {phase === 'downloading' && (
          <div
            className="update-progress"
            role="progressbar"
            aria-valuenow={percent}
            aria-label={t('Загрузка', 'Downloading')}
          >
            <i style={{ transform: 'scaleX(' + percent / 100 + ')' }} />
          </div>
        )}
        {phase === 'available' && notes && <div className="release-notes">{notes}</div>}
        {ready && <p>{instruction}</p>}
        {issue && <p role="alert">{issues[issue]}</p>}
        {error && (
          <p className="failed" role="alert">
            {error}
          </p>
        )}
        <div className="actions">
          <button className="quiet" onClick={() => run('releases')}>
            GitHub <ArrowUpRight size={14} />
          </button>
          {working ? (
            phase !== 'verifying' && (
              <button className="secondary" onClick={() => run('cancel')}>
                {t('Отменить', 'Cancel')}
              </button>
            )
          ) : ready ? (
            <button className="primary" onClick={() => run('open')}>
              {mac
                ? t('Открыть образ', 'Open disk image')
                : zip
                  ? t('Открыть архив', 'Open ZIP')
                  : t('Запустить установщик', 'Run installer')}
            </button>
          ) : phase === 'available' && bytes ? (
            <button className="primary" onClick={() => run('download')}>
              {t('Скачать', 'Download')} · {modelSize(bytes)}
            </button>
          ) : phase === 'current' ? (
            <button className="secondary" onClick={close}>
              {t('Закрыть', 'Close')}
            </button>
          ) : (
            <button className="primary" onClick={() => run('check')}>
              {t('Повторить', 'Try again')}
            </button>
          )}
        </div>
      </div>
    </Modal>
  )
}
