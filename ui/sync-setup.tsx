import { useState } from 'react'
import { ChevronDown, CircleHelp, Copy, RefreshCw, RotateCcw, Unplug } from 'lucide-react'
import type { Snapshot, ProbeResult } from '../desktop/domain'
import { t, translateMessage } from '../desktop/i18n'
import { repositoryName, validRepository } from '../sync/repository'
import { IconButton, Toggle, call, toast } from './common'
import { Segments } from './controls'
import './sync-setup.css'

function newKey() {
  const bytes = crypto.getRandomValues(new Uint8Array(32))
  return btoa(String.fromCharCode(...bytes))
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replace(/=+$/, '')
}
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

export function GitHubSettings({ s }: { s: Snapshot }) {
  const connected = !!(s.prefs.repo && s.keys.token)
  const [repo, setRepo] = useState(s.prefs.repo)
  const [token, setToken] = useState('')
  const [existingKey, setExistingKey] = useState('')
  const [generated, setGenerated] = useState(() => (connected ? '' : newKey()))
  const [mode, setMode] = useState<'new' | 'existing'>(connected ? 'existing' : 'new')
  const existing = mode === 'existing'
  const [encrypted, setEncrypted] = useState(s.prefs.encrypted)
  const [audio, setAudio] = useState(s.prefs.audio)
  const [autoSync, setAutoSync] = useState(s.prefs.autoSync)
  const [guide, expand] = useState(false)
  const [working, setWorking] = useState(false)
  const [report, setReport] = useState<ProbeResult>()
  const [disconnecting, disconnect] = useState(false)
  const busy = working || s.syncing
  const phrase = existing ? existingKey : generated
  const name = repositoryName(repo)
  const valid =
    validRepository(name) &&
    (!!token.trim() || connected) &&
    (!encrypted || !!phrase.trim() || (connected && s.keys.passphrase))
  const changed = token.trim() || phrase || audio !== s.prefs.audio || autoSync !== s.prefs.autoSync
  const prompt = t(
    'Помоги читать мой архив Resona без записи в него. Проверь Git и Node.js 22.18 или новее. Используй локальный клон приватного архива с доступом только на чтение и скрипт из репозитория davidyich/resona. Запусти node sync/read.mjs --repo "<путь к клону архива>". Ключ я введу сам в терминале или передам через RESONA_PASSPHRASE из менеджера паролей. Не запрашивай секреты в чате, не печатай их и не сохраняй в файлы. Покажи только число доступных записей.',
    'Help me read my Resona archive without writing to it. Check for Git and Node.js 22.18 or later. Use a read-only local clone of the private archive and the reader from davidyich/resona. Run node sync/read.mjs --repo "<archive clone path>". I will enter the key in the terminal or provide RESONA_PASSPHRASE through my password manager. Never request secrets in chat, print them or save them to files. Show only the number of available recordings.',
  )
  const error = (message: string) => setReport({ ok: false, message })
  async function submit(action: 'probe' | 'sync' | 'disconnect') {
    if (busy) return
    setWorking(true)
    setReport(undefined)
    const keys = {
      ...(token.trim() ? { token: token.trim() } : {}),
      ...(encrypted && phrase ? { passphrase: phrase } : {}),
    }
    const prefs = { repo: name, audio, encrypted, autoSync }
    try {
      if (action === 'disconnect') {
        await call(
          {
            op: 'settings',
            prefs: { repo: '', autoSync: false, audio: false, encrypted: true },
            keys: { token: '', passphrase: '' },
          },
          error,
        )
      } else if (action === 'probe') {
        const response = await call<ProbeResult>(
          { op: 'probe', target: 'github', prefs: { ...s.prefs, ...prefs }, keys },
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
          const result = await call<ProbeResult>(
            { op: 'probe', target: 'github', prefs: { ...s.prefs, ...prefs }, keys },
            error,
          )
          if (!result?.ok) {
            if (result) setReport(result)
            return
          }
          if (!(await call<boolean>({ op: 'settings', prefs, keys }, error))) return
          setToken('')
          setExistingKey('')
          if (autoSync && !s.prefs.autoSync) return
        }
        await call({ op: 'sync' }, error)
      }
    } finally {
      setWorking(false)
    }
  }
  const repoHint = t(
    'Нажмите, чтобы создать пустой приватный репозиторий GitHub. Выберите Private. Можно вставить ссылку или owner/repo.',
    'Click to create an empty GitHub repository. Select Private. Paste its URL or owner/repo.',
  )
  const tokenHint = t(
    'Нажмите, чтобы создать Fine-grained personal access token. В Repository access выберите Only select repositories и только приватный архив. В Permissions → Contents выберите Read and write. Metadata добавится автоматически. Остальные права не нужны. Нажмите Generate token и вставьте токен сюда.',
    'Click to create a fine-grained personal access token. Under Repository access choose Only select repositories and your private archive. Under Permissions set Contents to Read and write. Metadata is automatic. Leave other permissions off. Click Generate token and paste it here.',
  )
  const saved = t('Сохранён · введите для замены', 'Saved · type to replace')
  return (
    <>
      <h2>GitHub</h2>
      <div className="group sync-block">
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
        <label className="sync-input">
          <span>{t('Репозиторий', 'Repository')}</span>
          <Help href="https://github.com/new" hint={repoHint} />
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
        </label>
        <label className="sync-input">
          <span>{t('Токен', 'Token')}</span>
          <Help href="https://github.com/settings/personal-access-tokens/new" hint={tokenHint} />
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
        </label>
        <div className="sync-line">
          {connected && (
            <button className="quiet" disabled={busy} onClick={() => disconnect(!disconnecting)}>
              <Unplug size={15} />
              {t('Отключить', 'Disconnect')}
            </button>
          )}
          <button className="secondary" disabled={busy || !valid} onClick={() => void submit('probe')}>
            {t('Проверить подключение', 'Test connection')}
          </button>
        </div>
        {disconnecting && (
          <div className="sync-line">
            <small>
              {t(
                'Записи останутся на компьютере и в GitHub. Ключ и токен будут удалены с этого устройства.',
                'Recordings stay on this computer and GitHub. The local token and archive key will be removed.',
              )}
            </small>
            <button className="secondary" disabled={busy} onClick={() => void submit('disconnect')}>
              {t('Подтвердить', 'Confirm')}
            </button>
          </div>
        )}
      </div>
      <div className="group sync-block">
        <div className="sync-line">
          <span>{t('Шифрование архива', 'Archive encryption')}</span>
          <Toggle
            label={t('Шифрование архива', 'Archive encryption')}
            checked={encrypted}
            disabled={busy || connected}
            onChange={(v) => {
              setEncrypted(v)
              if (v && !existing && !generated) setGenerated(newKey())
              setReport(undefined)
            }}
          />
        </div>
        {encrypted && (
          <div className="sync-input">
            <span>{t('Ключ', 'Key')}</span>
            <input
              disabled={busy}
              type="password"
              aria-label={t('Ключ шифрования', 'Encryption key')}
              autoComplete="new-password"
              value={phrase}
              placeholder={
                connected && s.keys.passphrase
                  ? saved
                  : t('Ключ с первого устройства', 'Key from first device')
              }
              onChange={(e) => {
                ;(existing ? setExistingKey : setGenerated)(e.target.value)
                setReport(undefined)
              }}
            />
            {!existing && (
              <IconButton
                label={t('Создать другой ключ', 'Regenerate key')}
                disabled={busy}
                onClick={() => {
                  setGenerated(newKey())
                  setReport(undefined)
                }}
              >
                <RotateCcw />
              </IconButton>
            )}
            <IconButton
              label={t('Скопировать ключ', 'Copy key')}
              disabled={!phrase && !(connected && s.keys.passphrase)}
              onClick={async () => {
                if (await call({ op: 'copyPhrase', value: phrase || undefined }, error))
                  toast(t('Ключ скопирован на минуту', 'Key copied for one minute'))
              }}
            >
              <Copy />
            </IconButton>
          </div>
        )}
        <small>
          {encrypted
            ? existing && !connected
              ? t(
                  'Скопируйте ключ на первом устройстве в настройках синхронизации.',
                  'Copy the key from Sync settings on your first device.',
                )
              : t(
                  'Сохраните ключ в менеджере паролей. Он понадобится на других устройствах.',
                  'Save the key in your password manager for your other devices.',
                )
            : t(
                'Все, у кого есть доступ к репозиторию, смогут прочитать записи.',
                'Anyone with repository access can read your recordings.',
              )}
        </small>
      </div>
      <div className="group sync-block">
        <div className="sync-line">
          <span>{t('Включать аудио', 'Include audio')}</span>
          <Toggle
            label={t('Включать аудио', 'Include audio')}
            checked={audio}
            disabled={busy}
            onChange={setAudio}
          />
        </div>
        <div className="sync-line">
          <span>{t('Автосинхронизация каждые 2 минуты', 'Auto-sync every 2 minutes')}</span>
          <Toggle
            label={t('Автосинхронизация', 'Auto-sync')}
            checked={autoSync}
            disabled={busy}
            onChange={setAutoSync}
          />
        </div>
      </div>
      <div className="sync-line sync-submit">
        <small
          role="status"
          className={report ? (report.ok ? 'good' : 'failed') : s.syncFailed ? 'failed' : ''}
        >
          {translateMessage(report?.message || s.syncText || '')}
        </small>
        <button className="primary" disabled={busy || !valid} onClick={() => void submit('sync')}>
          <RefreshCw size={15} className={busy ? 'spin' : ''} />
          {busy
            ? t('Подождите…', 'Working…')
            : connected
              ? changed
                ? t('Сохранить и синхронизировать', 'Save and sync')
                : t('Синхронизировать', 'Sync')
              : t('Подключить и синхронизировать', 'Connect and sync')}
        </button>
      </div>
      <button className="sync-guide-toggle" aria-expanded={guide} onClick={() => expand(!guide)}>
        {t('Как подключить другое устройство или агента', 'Connect another device or agent')}
        <ChevronDown size={16} />
      </button>
      {guide && (
        <div className="group sync-block sync-guide">
          <p>
            {t(
              'На другом компьютере выберите «Существующий». Вставьте адрес репозитория, токен для него и тот же ключ. Устанавливать Git и GitHub CLI для Resona не нужно.',
              'On your other computer, choose Existing archive. Enter the repository URL, a token for it and the same key. Resona works without Git or GitHub CLI.',
            )}
          </p>
          <p>
            {t(
              'Для локального агента достаточно включить CLI в разделе «ИИ». Для чтения отдельной копии архива передайте агенту эту инструкцию.',
              'For a local agent, enable the CLI in AI settings. For a separate copy of the archive, share these instructions with the agent.',
            )}
          </p>
          <p>{prompt}</p>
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
        </div>
      )}
    </>
  )
}
