import { useState } from 'react'
import { CircleHelp, Copy, RefreshCw, Unplug } from 'lucide-react'
import type { Snapshot, ProbeResult } from '../desktop/domain'
import { t, translateMessage } from '../desktop/i18n'
import { repositoryName, validRepository } from '../sync/repository'
import { IconButton, Modal, Toggle, call, toast } from './common'
import { Segments, Select } from './controls'
import { LibraryEncryption } from './library-encryption'
import { Spinner } from './spinner'
import './sync-setup.css'

function Help({ hint, href }: { hint: string; href: string }) {
  return (
    <a
      className="sync-help"
      data-hint={hint}
      aria-label={hint}
      target="_blank"
      rel="noreferrer"
      href={href}
    >
      <CircleHelp size={15} />
    </a>
  )
}

export function DataSettings({ s }: { s: Snapshot }) {
  const [password, setPassword] = useState('')
  const connected = !!(s.prefs.repo && s.keys.token)
  const [repo, setRepo] = useState(s.prefs.repo)
  const [token, setToken] = useState('')
  const [existingKey, setExistingKey] = useState('')
  const [mode, setMode] = useState<'new' | 'existing'>(connected ? 'existing' : 'new')
  const existing = connected || mode === 'existing'
  const [encrypted, setEncrypted] = useState(s.prefs.encrypted)
  const [audio, setAudio] = useState(s.prefs.audio)
  const [interval, setInterval] = useState(connected ? (s.prefs.autoSync ? s.prefs.syncMinutes : 0) : 2)
  const [guide, expand] = useState(false)
  const [working, setWorking] = useState(false)
  const [report, setReport] = useState<ProbeResult>()
  const [disconnecting, disconnect] = useState(false)
  const busy = working || s.syncing
  const shared = encrypted && !existing && s.libraryProtection !== 'plain'
  const phrase = existing ? existingKey : password
  const name = repositoryName(repo)
  const valid =
    validRepository(name) &&
    (!!token.trim() || connected) &&
    (!encrypted || shared || !!phrase.trim() || (connected && s.keys.passphrase))
  const changed = !!(
    token.trim() ||
    existingKey ||
    audio !== s.prefs.audio ||
    interval !== (s.prefs.autoSync ? s.prefs.syncMinutes : 0)
  )
  const error = (message: string) => setReport({ ok: false, message })
  const prompt = t(
    'Помоги читать мой архив Resona без записи в него. Проверь Git и Node.js 22.18 или новее. Используй локальный клон приватного архива с доступом только на чтение и скрипт из репозитория davidyich/resona. Запусти node sync/read.mjs --repo "<путь к клону архива>". Пароль я введу сам в терминале или передам через RESONA_PASSPHRASE из менеджера паролей. Не запрашивай секреты в чате, не печатай их и не сохраняй в файлы. Покажи только число доступных записей.',
    'Help me read my Resona archive without writing to it. Check for Git and Node.js 22.18 or later. Use a read-only local clone of the private archive and the reader from davidyich/resona. Run node sync/read.mjs --repo "<archive clone path>". I will enter the password in the terminal or provide RESONA_PASSPHRASE through my password manager. Never request secrets in chat, print them or save them to files. Show only the number of available recordings.',
  )
  async function submit(action: 'probe' | 'sync' | 'disconnect') {
    if (busy) return
    setWorking(true)
    setReport(undefined)
    const keys = {
      ...(token.trim() ? { token: token.trim() } : {}),
      ...(encrypted && phrase ? { passphrase: phrase } : {}),
    }
    const prefs = {
      repo: name,
      audio,
      encrypted,
      autoSync: interval > 0,
      syncMinutes: interval || s.prefs.syncMinutes,
    }
    try {
      if (action === 'disconnect') {
        await call<boolean>(
          {
            op: 'settings',
            prefs: { repo: '', autoSync: false, audio: false, encrypted: true },
            keys: { token: '', passphrase: '' },
          },
          error,
        )
      } else if (action === 'probe') {
        const response = await call<ProbeResult>(
          {
            op: 'probe',
            target: 'github',
            prefs: { ...s.prefs, ...prefs },
            keys,
            useLibraryPassword: shared,
          },
          error,
        )
        if (response) setReport(response)
      } else if (!connected) {
        await call(
          {
            op: 'connectSync',
            ...prefs,
            existing,
            token: token.trim(),
            passphrase: encrypted ? phrase : '',
          },
          error,
        )
      } else {
        if (changed) {
          if (token.trim() || existingKey) {
            const result = await call<ProbeResult>(
              { op: 'probe', target: 'github', prefs: { ...s.prefs, ...prefs }, keys },
              error,
            )
            if (!result?.ok) {
              if (result) setReport(result)
              return
            }
          }
          if (!(await call<boolean>({ op: 'settings', prefs, keys }, error))) return
          setToken('')
          setExistingKey('')
          if (interval && !s.prefs.autoSync) return
        }
        await call({ op: 'sync' }, error)
      }
    } finally {
      setWorking(false)
    }
  }
  const repoHint = t(
    'Создайте пустой приватный репозиторий GitHub: выберите Private. Вставьте ссылку или owner/repo.',
    'Create an empty GitHub repository and select Private. Paste its URL or owner/repo.',
  )
  const tokenHint = t(
    'Создайте Fine-grained personal access token. В Repository access выберите Only select repositories и только приватный архив. В Permissions → Contents выберите Read and write. Metadata добавится автоматически. Остальные права не нужны. Нажмите Generate token и вставьте токен сюда.',
    'Create a fine-grained personal access token. Under Repository access choose Only select repositories and your private archive. Under Permissions set Contents to Read and write. Metadata is automatic. Leave other permissions off. Click Generate token and paste it here.',
  )
  const saved = t('Сохранён · введите для замены', 'Saved · type to replace')
  return (
    <>
      <LibraryEncryption
        s={s}
        password={password}
        onChange={() => {
          setPassword('')
          setReport(undefined)
        }}
      >
        <div className="row archive-protection">
          <span>
            <strong>{t('Архив GitHub', 'GitHub archive')}</strong>
            <small>
              {!encrypted
                ? t(
                    'Без шифрования. Записи доступны всем, кто может читать репозиторий.',
                    'Unencrypted. Anyone with repository access can read the recordings.',
                  )
                : connected
                  ? t('Архив зашифрован.', 'Archive encrypted.')
                  : existing
                    ? t(
                        'Введите пароль с первого устройства.',
                        'Enter the password from your first device.',
                      )
                    : shared
                      ? t(
                          'Новый архив будет защищён паролем библиотеки.',
                          'The new archive will use your library password.',
                        )
                      : t(
                          'Сохраните пароль для подключения других устройств.',
                          'Save the password to connect other devices.',
                        )}
            </small>
          </span>
          {encrypted &&
            !shared &&
            (!existing && !password ? (
              <button
                className="secondary"
                disabled={busy}
                onClick={async () => {
                  const value = await call<string>({ op: 'libraryPassword' }, error)
                  if (value) setPassword(value)
                }}
              >
                {t('Создать пароль', 'Create password')}
              </button>
            ) : (
              <div className="sync-key-control">
                <input
                  name="resona-archive-password"
                  disabled={busy}
                  type="password"
                  readOnly={!existing}
                  aria-label={t('Пароль архива', 'Archive password')}
                  autoComplete="new-password"
                  value={phrase}
                  placeholder={
                    connected && s.keys.passphrase ? saved : t('Пароль архива', 'Archive password')
                  }
                  onChange={(e) => {
                    setExistingKey(e.target.value)
                    setReport(undefined)
                  }}
                />
                <IconButton
                  label={t('Скопировать пароль архива', 'Copy archive password')}
                  disabled={busy || (!phrase && !(connected && s.keys.passphrase))}
                  onClick={async () => {
                    if (await call({ op: 'copyPhrase', value: phrase || undefined }, error))
                      toast(t('Пароль скопирован на минуту', 'Password copied for one minute'))
                  }}
                >
                  <Copy />
                </IconButton>
              </div>
            ))}
          {!connected && (
            <Toggle
              label={t('Шифрование архива', 'Archive encryption')}
              checked={encrypted}
              disabled={busy}
              onChange={(v) => {
                setEncrypted(v)
                setReport(undefined)
              }}
            />
          )}
        </div>
      </LibraryEncryption>
      {s.markdownError && s.libraryProtection === 'plain' && (
        <p className="failed" role="alert">
          {t(
            'Изменения сохранены в библиотеке. Не удалось обновить файлы в папке Objects.',
            'Changes were saved in the library. Files in the Objects folder could not be updated.',
          )}
        </p>
      )}
      <div className="sync-settings">
        <div className="settings-title">
          <h2>{t('Синхронизация GitHub', 'GitHub sync')}</h2>
          {!connected && (
            <Segments
              label={t('Архив', 'Archive')}
              options={[
                { id: 'new', label: t('Новый архив', 'New archive') },
                { id: 'existing', label: t('Существующий', 'Existing archive') },
              ]}
              value={mode}
              disabled={busy}
              onChange={(v) => {
                setMode(v)
                setReport(undefined)
              }}
            />
          )}
        </div>
        <div className="group sync-block sync-connection">
          <label className="sync-input">
            <span>{t('Репозиторий', 'Repository')}</span>
            <span className="sync-input-control">
              <input
                aria-label={t('Репозиторий GitHub', 'GitHub repository')}
                readOnly={connected}
                disabled={busy}
                spellCheck={false}
                autoCorrect="off"
                placeholder="owner/repo"
                value={repo}
                onChange={(e) => {
                  const value = e.target.value
                  setRepo(value.includes('github.com') ? repositoryName(value) : value)
                  setReport(undefined)
                }}
                onBlur={() => setRepo(name)}
              />
              <Help href="https://github.com/new" hint={repoHint} />
            </span>
          </label>
          <label className="sync-input">
            <span>{t('Токен', 'Token')}</span>
            <span className="sync-input-control">
              <input
                aria-label="GitHub token"
                disabled={busy}
                type="password"
                autoComplete="new-password"
                placeholder={connected ? saved : 'github_pat_…'}
                value={token}
                onChange={(e) => {
                  setToken(e.target.value)
                  setReport(undefined)
                }}
              />
              <Help href="https://github.com/settings/personal-access-tokens/new" hint={tokenHint} />
            </span>
          </label>
        </div>
        <div className="group sync-block sync-options">
          <div className="sync-line sync-interval">
            <span>{t('Автосинхронизация', 'Auto-sync')}</span>
            <Select
              aria-label={t('Автосинхронизация', 'Auto-sync')}
              disabled={busy}
              value={interval}
              onChange={(e) => setInterval(Number(e.target.value))}
            >
              <option value={0}>{t('Выключено', 'Off')}</option>
              <option value={2}>{t('Каждые 2 минуты', 'Every 2 minutes')}</option>
              <option value={5}>{t('Каждые 5 минут', 'Every 5 minutes')}</option>
              <option value={10}>{t('Каждые 10 минут', 'Every 10 minutes')}</option>
              <option value={1440}>{t('Ежедневно', 'Daily')}</option>
            </Select>
          </div>
          <div className="sync-line">
            <span>{t('Включать аудио', 'Include audio')}</span>
            <Toggle
              label={t('Включать аудио', 'Include audio')}
              checked={audio}
              disabled={busy}
              onChange={setAudio}
            />
          </div>
        </div>
        <div className="sync-submit">
          <small
            role="status"
            className={
              report
                ? report.ok
                  ? 'good'
                  : 'failed'
                : s.syncFailed
                  ? 'failed'
                  : s.lastSync && !s.syncing
                    ? 'good'
                    : ''
            }
          >
            {translateMessage(report?.message || s.syncText || '')}
          </small>
          {disconnecting ? (
            <div className="sync-disconnect">
              <small>
                {t(
                  'Записи останутся на компьютере и в GitHub. Токен будет удалён с устройства. Сохраните пароль архива перед отключением.',
                  'Recordings stay on this computer and GitHub. The token will be removed from this device. Save the archive password before disconnecting.',
                )}
              </small>
              <div className="sync-submit-buttons">
                <button className="secondary" disabled={busy} onClick={() => disconnect(false)}>
                  {t('Отмена', 'Cancel')}
                </button>
                <button
                  className="primary danger"
                  disabled={busy}
                  onClick={() => void submit('disconnect')}
                >
                  {t('Отключить GitHub', 'Disconnect GitHub')}
                </button>
              </div>
            </div>
          ) : (
            <div className="sync-submit-row">
              <button
                className="secondary sync-guide-toggle"
                aria-haspopup="dialog"
                data-hint={t('Другое устройство или агент', 'Another device or agent')}
                onClick={() => expand(true)}
              >
                <CircleHelp size={15} aria-hidden />
                {t('Как подключить', 'How to connect')}
              </button>
              <div className="sync-submit-buttons">
                {connected && (
                  <button className="secondary danger" disabled={busy} onClick={() => disconnect(true)}>
                    <Unplug size={15} />
                    {t('Отключить', 'Disconnect')}
                  </button>
                )}
                <button
                  className="secondary"
                  disabled={busy || !valid}
                  onClick={() => void submit('probe')}
                >
                  {t('Проверить', 'Test connection')}
                </button>
                <button
                  className="primary"
                  disabled={busy || !valid}
                  onClick={() => void submit('sync')}
                >
                  {busy ? <Spinner size={15} /> : <RefreshCw size={15} />}
                  {busy
                    ? t('Подождите…', 'Working…')
                    : connected
                      ? changed
                        ? t('Сохранить и синхронизировать', 'Save and sync')
                        : t('Синхронизировать', 'Sync')
                      : t('Подключить и синхронизировать', 'Connect and sync')}
                </button>
              </div>
            </div>
          )}
        </div>
        {guide && (
          <Modal
            title={t('Другое устройство или агент', 'Another device or agent')}
            close={() => expand(false)}
          >
            <div className="sync-guide">
              <p>
                {t(
                  'На другом компьютере откройте «Данные» → «Синхронизация GitHub» → «Существующий». Вставьте адрес репозитория, токен для него и пароль архива. Записи объединятся; разные версии сохранятся отдельно. Git и GitHub CLI не нужны.',
                  'On your other computer, open Data → GitHub sync → Existing archive. Enter the repository URL, a token for it and the archive password. Recordings are combined; divergent versions stay separate. Git and GitHub CLI are not required.',
                )}
              </p>
              <p>
                {t(
                  'Для локального агента включите CLI в разделе «Анализ». Для чтения отдельной копии архива передайте агенту эту инструкцию.',
                  'For a local agent, enable the CLI in Analysis settings. For a separate copy of the archive, share these instructions with the agent.',
                )}
              </p>
              <p>{prompt}</p>
              <div className="actions">
                <button
                  className="secondary"
                  onClick={() =>
                    void navigator.clipboard.writeText(prompt).then(
                      () => toast(t('Инструкция скопирована', 'Prompt copied')),
                      () => toast(t('Буфер обмена недоступен', 'Clipboard unavailable')),
                    )
                  }
                >
                  <Copy size={15} />
                  {t('Скопировать промпт', 'Copy prompt')}
                </button>
                <button className="primary" onClick={() => expand(false)}>
                  {t('Готово', 'Done')}
                </button>
              </div>
            </div>
          </Modal>
        )}
      </div>
    </>
  )
}
