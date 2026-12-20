import { Spinner } from './spinner'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { ArrowUpRight, CheckCircle2, ChevronDown, Download, RefreshCw } from 'lucide-react'
import type { Command, SupportPage, UpdateState } from '../desktop/domain'
import { t, uiLanguage } from '../desktop/i18n'
import { releaseNotes } from '../desktop/release-notes'
import { Modal, call, modelSize } from './common'
import { ReleaseMarkdown } from './release-markdown'
import { GitHubIcon } from './github-icon'
import './support.css'

type Action = Extract<Command, { op: 'updates' }>['action']
type Props = {
  page: SupportPage
  mac: boolean
  testBuild: boolean
  open: (page?: SupportPage) => void
}

function GitHubButton({ onClick }: { onClick: () => void }) {
  return (
    <button className="quiet" onClick={onClick}>
      <GitHubIcon size={16} /> GitHub
    </button>
  )
}

function ReleaseNotes({ text, openLink }: { text: string; openLink: (url: string) => void }) {
  const scroll = useRef<HTMLDivElement>(null)
  const content = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const viewport = scroll.current!
    const body = content.current!
    const updateFade = () => {
      const top = Math.max(0, viewport.scrollTop)
      const remaining = Math.max(0, viewport.scrollHeight - viewport.clientHeight - top)
      body.style.setProperty('--notes-top', top + 'px')
      body.style.setProperty('--notes-height', viewport.clientHeight + 'px')
      body.style.setProperty('--notes-fade-start', Math.min(14, top) + 'px')
      body.style.setProperty('--notes-fade-end', Math.min(14, remaining) + 'px')
    }
    viewport.scrollTop = 0
    updateFade()
    const observer = new ResizeObserver(updateFade)
    observer.observe(viewport)
    observer.observe(body)
    viewport.addEventListener('scroll', updateFade, { passive: true })
    return () => {
      observer.disconnect()
      viewport.removeEventListener('scroll', updateFade)
    }
  }, [text])
  return (
    <div className="release-notes" lang={uiLanguage()}>
      <div
        className="release-notes-scroll"
        ref={scroll}
        tabIndex={0}
        role="region"
        aria-label={t('Что нового', 'What’s new')}
      >
        <div className="release-notes-content" ref={content}>
          <ReleaseMarkdown text={text} openLink={openLink} />
        </div>
      </div>
    </div>
  )
}

export function WhatsNew({
  version,
  notes,
  close,
}: {
  version: string
  notes: string
  close: () => void
}) {
  const [error, fail] = useState('')
  const openLink = (url: string) => void call({ op: 'openReleaseLink', url }, fail)
  return (
    <Modal title={t('Что нового в Resona ', 'What’s new in Resona ') + version} close={close}>
      <div className="support update-view">
        <ReleaseNotes text={releaseNotes(notes, uiLanguage())} openLink={openLink} />
        {error && <p role="alert">{error}</p>}
        <div className="actions">
          <GitHubButton
            onClick={() => void call({ op: 'updates', action: 'installedRelease' }, fail)}
          />
          <button className="secondary" onClick={close}>
            {t('Закрыть', 'Close')}
          </button>
        </div>
      </div>
    </Modal>
  )
}

function Help({
  mac,
  version,
  check,
  testBuild,
}: {
  mac: boolean
  version: string
  check: () => void
  testBuild: boolean
}) {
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
        'Включите музыку, откройте «Настройки → Система», нажмите «Проверить звук» и говорите. «Тишина» означает, что во время проверки от источника не поступил сигнал.',
        'Start playing music. In Settings → System, click Check audio and speak. Silent means that no signal was detected during the test.',
      ),
    ],
    [
      t('Диктовка и названия', 'Dictation and spelling'),
      t(
        'В «Настройки → Система» задайте сочетания для удержания и диктовки без рук. Нажмите на диктовку, чтобы скопировать текст. Варианты произношения добавляются в «Словаре».',
        'Set hold and hands-free shortcuts in Settings → System. Click a dictation to copy its text. Add pronunciations in Dictionary.',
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
        'В «Настройки → Данные» можно зашифровать библиотеку и подключить приватный репозиторий GitHub или свой сервер Cloudflare. Библиотека и новый зашифрованный архив используют один пароль. Сохраните его в менеджере паролей. Автосинхронизация нового подключения работает каждые две минуты. Интервал можно изменить или выключить обмен.',
        'In Settings → Data, encrypt the library or connect a private GitHub repository or your own Cloudflare server. The protected library and a new encrypted archive share one password. Save it in your password manager. New connections sync every two minutes. You can change the interval or turn auto-sync off.',
      ),
    ],
    [
      t('Обновления', 'Updates'),
      testBuild
        ? t(
            'Resona Test проверяет тестовые выпуски в приватном репозитории resona-work. Используйте GitHub CLI или отдельный токен для чтения этого репозитория.',
            'Resona Test checks the private resona-work repository for beta releases. Use GitHub CLI or a separate token with read access to that repository.',
          )
        : t(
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
      <section className="support-documents" aria-labelledby="support-documents-heading">
        <h2 id="support-documents-heading">{t('Документы', 'Documents')}</h2>
        <div className="support-links">
          <button className="secondary" onClick={() => void call({ op: 'guide', doc: 'GUIDE' })}>
            {t('Руководство', 'Guide')} <ArrowUpRight size={14} />
          </button>
          <button className="secondary" onClick={() => void call({ op: 'guide', doc: 'INSTALL' })}>
            {t('Установка', 'Installation')} <ArrowUpRight size={14} />
          </button>
        </div>
      </section>
      <div className="support-version">
        <span>
          {testBuild ? 'Resona Test' : 'Resona'} {version} · {mac ? 'macOS' : 'Windows'}
        </span>
        <button className="secondary" onClick={check}>
          <RefreshCw size={15} />
          {t('Проверить обновления', 'Check for updates')}
        </button>
      </div>
    </>
  )
}

export function Support({ page, mac, testBuild, open }: Props) {
  const [accessOpen, showAccess] = useState<boolean>()
  const [token, changeToken] = useState('')
  const [saved, markSaved] = useState<boolean>()
  const [replacing, replaceToken] = useState(false)
  const [saving, setSaving] = useState(false)
  useEffect(() => {
    if (__RESONA_TEST_TOOLS__ && testBuild)
      void call<boolean>({ op: 'testUpdateAccess', action: 'status' }).then((value) =>
        markSaved(!!value),
      )
  }, [testBuild])
  const changeAccess = __RESONA_TEST_TOOLS__
    ? async (clear: boolean) => {
        if (saving || (!clear && !token.trim())) return
        setSaving(true)
        fail('')
        const result = await call<boolean>(
          clear
            ? { op: 'testUpdateAccess', action: 'clear' }
            : { op: 'testUpdateAccess', action: 'save', token: token.trim() },
          fail,
        )
        setSaving(false)
        if (!result) return
        markSaved(!clear)
        changeToken('')
        replaceToken(false)
        showAccess(true)
      }
    : undefined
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
  const working =
    phase === 'checking' || phase === 'downloading' || phase === 'verifying' || phase === 'installing'
  const ready = phase === 'ready'
  const access = __RESONA_TEST_TOOLS__ && testBuild && (accessOpen ?? issue === 'access') && !working
  const restart = state.installation === 'restart'
  const zip = state.name?.endsWith('.zip')
  const localizedNotes = notes ? releaseNotes(notes, uiLanguage()) : ''
  const close = () => open()
  if (page === 'help')
    return (
      <Modal title={t('Помощь по Resona', 'Resona help')} close={close}>
        <div className="support">
          <Help mac={mac} testBuild={testBuild} version={installed} check={() => open('updates')} />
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
      'Не удалось сохранить файл. Проверьте свободное место на диске.',
      'Could not save the file. Check the available disk space.',
    ),
    install: t(
      'Автоматическая установка недоступна. Откройте скачанный пакет и завершите обновление вручную.',
      'Automatic installation is unavailable. Open the downloaded package to finish updating manually.',
    ),
  }
  const heading = {
    idle: t('Версия Resona', 'Resona version'),
    checking: t('Проверяем GitHub…', 'Checking GitHub…'),
    current: t('Обновлений нет', 'Up to date'),
    available:
      (testBuild
        ? t('Доступна Resona Test ', 'Resona Test available · ')
        : t('Доступна Resona ', 'Resona available · ')) + latest,
    downloading: t('Загрузка', 'Downloading') + ' · ' + percent + '%',
    verifying: t('Проверяем файл…', 'Verifying file…'),
    installing: t('Готовим обновление и перезапуск…', 'Preparing update and restart…'),
    ready: t('Пакет проверен', 'Package verified'),
    error:
      testBuild && issue === 'access'
        ? t('Нужен доступ к resona-work', 'Access to resona-work required')
        : t('Проверка не завершена', 'Check incomplete'),
  }
  const instruction = testBuild
    ? mac
      ? t(
          'Откройте образ и перетащите Resona Test в «Программы» с заменой. Обычная Resona останется на месте.',
          'Open the disk image and drag Resona Test into Applications to replace it. The regular Resona app stays in place.',
        )
      : zip
        ? t(
            'Распакуйте архив в новую папку и запустите Resona Test.exe.',
            'Extract the ZIP to a new folder and run Resona Test.exe.',
          )
        : t(
            'Resona Test закроется. Завершите установку и снова откройте Resona Test.',
            'Resona Test will quit. Finish the installation and reopen Resona Test.',
          )
    : mac
      ? t(
          'При открытии образа Resona закроется. Перетащите приложение по стрелке в «Программы», подтвердите замену и откройте Resona оттуда.',
          'Resona will quit when the disk image opens. Drag the app along the arrow to Applications, confirm replacement and reopen Resona from there.',
        )
      : zip
        ? t(
            'Resona закроется. Распакуйте архив в новую папку и запустите Resona.exe.',
            'Resona will quit. Extract the archive to a new folder and run Resona.exe.',
          )
        : t(
            'При запуске установщика Resona закроется. Подтвердите установку и оставьте «Запустить Resona» включённым на последнем шаге.',
            'Resona will quit when the installer starts. Confirm installation and leave Run Resona selected on the final step.',
          )
  return (
    <Modal
      title={
        testBuild ? t('Обновления Resona Test', 'Resona Test updates') : t('Обновления', 'Updates')
      }
      close={close}
    >
      <div className="support update-view">
        <div className="update-summary" role="status">
          {working ? <Spinner /> : ready || phase === 'current' ? <CheckCircle2 /> : <Download />}
          <div>
            <strong>{heading[phase]}</strong>
            <p>
              {t('Установлена', 'Installed')} {installed}
              {testBuild
                ? t(' · Тестовый канал', ' · Beta channel')
                : preview && t(' · Предварительный выпуск', ' · Preview release')}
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
        {!access &&
          ['current', 'available', 'downloading', 'ready'].includes(phase) &&
          localizedNotes && (
            <ReleaseNotes
              text={localizedNotes}
              openLink={(url) => void call({ op: 'openReleaseLink', url }, fail)}
            />
          )}
        {ready && (
          <p>
            {restart
              ? t(
                  'Сохраните изменения в открытых окнах перед нажатием. Resona установит проверенное обновление и откроется снова. Записи, настройки и модели сохраняются.',
                  'Save changes in open windows before continuing. Resona will install the verified update and reopen. Recordings, settings and models are kept.',
                )
              : instruction}
          </p>
        )}
        {phase === 'available' && !restart && !access && (
          <p className="update-installation-note">
            {t(
              'Сборки без доверенной подписи обновляются вручную. На Mac автоматический перезапуск доступен для проверенных Apple выпусков того же издателя. Записи, настройки и модели сохраняются.',
              'Builds without a trusted signature require manual installation. On Mac, install and restart is available for Apple-verified releases from the same publisher. Recordings, settings and models are kept.',
            )}
          </p>
        )}
        {__RESONA_TEST_TOOLS__ && access && (
          <form
            className="update-access"
            onSubmit={(event) => {
              event.preventDefault()
              void changeAccess?.(false)
            }}
          >
            <p>
              {t(
                'Войдите в GitHub CLI или создайте отдельный токен для davidyich/resona-work с правом Contents → Read-only. Токен хранится только на этом устройстве.',
                'Sign in to GitHub CLI or create a separate token for davidyich/resona-work with Contents → Read-only. The token stays on this device.',
              )}
            </p>
            {saved !== undefined && (
              <p role="status">
                {saved ? t('Токен сохранён', 'Token saved') : t('Токен не сохранён', 'No saved token')}
              </p>
            )}
            {saved !== undefined && (!saved || replacing) && (
              <div className="update-token">
                <input
                  type="password"
                  aria-label={t('Токен для обновлений', 'Update token')}
                  value={token}
                  onChange={(e) => changeToken(e.target.value)}
                  maxLength={1024}
                  autoComplete="off"
                  spellCheck={false}
                />
                <button type="submit" className="primary" disabled={saving || !token.trim()}>
                  {t('Сохранить', 'Save')}
                </button>
              </div>
            )}
            <div className="update-token-links">
              <button
                type="button"
                className="secondary"
                onClick={() => void call({ op: 'testUpdateAccess', action: 'create' }, fail)}
              >
                {t('Создать токен', 'Create token')} <ArrowUpRight size={14} />
              </button>
              {saved && (
                <>
                  <button
                    type="button"
                    className="secondary"
                    disabled={saving}
                    onClick={() => {
                      replaceToken(!replacing)
                      changeToken('')
                    }}
                  >
                    {replacing ? t('Отменить замену', 'Cancel replacement') : t('Заменить', 'Replace')}
                  </button>
                  <button
                    type="button"
                    className="secondary"
                    disabled={saving}
                    onClick={() => void changeAccess?.(true)}
                  >
                    {t('Удалить', 'Remove')}
                  </button>
                </>
              )}
            </div>
          </form>
        )}
        {issue && !(testBuild && issue === 'access') && <p role="alert">{issues[issue]}</p>}
        {error && (
          <p className="failed" role="alert">
            {error}
          </p>
        )}
        <div className="actions">
          <GitHubButton onClick={() => run('releases')} />
          {__RESONA_TEST_TOOLS__ && testBuild && (
            <button
              type="button"
              className="quiet"
              disabled={working || saving}
              aria-expanded={access}
              onClick={() => {
                showAccess(!access)
                replaceToken(false)
                changeToken('')
              }}
            >
              {t('Доступ', 'Access')}
            </button>
          )}
          {working ? (
            phase !== 'verifying' &&
            phase !== 'installing' && (
              <button className="secondary" onClick={() => run('cancel')}>
                {t('Отменить', 'Cancel')}
              </button>
            )
          ) : ready ? (
            <button className="primary" onClick={() => run('open')}>
              {restart
                ? t('Обновить и перезапустить', 'Update and restart')
                : mac
                  ? t('Открыть образ', 'Open disk image')
                  : zip
                    ? t('Открыть архив', 'Open ZIP')
                    : t('Запустить установщик', 'Run installer')}
            </button>
          ) : access ? (
            <button
              className="secondary"
              disabled={saving}
              onClick={() => {
                showAccess(undefined)
                replaceToken(false)
                changeToken('')
                run('check')
              }}
            >
              {t('Проверить', 'Check')}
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
