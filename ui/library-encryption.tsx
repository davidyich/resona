import { useState } from 'react'
import { Check, Copy } from 'lucide-react'
import type { Snapshot } from '../desktop/domain'
import { t, translateMessage } from '../desktop/i18n'
import { Modal, act, call } from './common'

// The OS unlocks a protected library normally. A saved recovery password is only
// requested after system access failed and the user explicitly chose recovery.
export function UnlockLibrary({ retry }: { retry: () => void }) {
  const [recover, setRecover] = useState(false)
  const [password, setPassword] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  return (
    <div className="welcome locked-library">
      <h1>{t('Библиотека закрыта', 'Library locked')}</h1>
      {recover ? (
        <form
          className="library-unlock"
          onSubmit={async (event) => {
            event.preventDefault()
            if (busy || !password.trim()) return
            setBusy(true)
            setError('')
            const ok = await call<boolean>({ op: 'unlock', password: password.trim() }, setError)
            if (!ok) {
              if (ok === false)
                setError(
                  t(
                    'Пароль не подходит к этой библиотеке.',
                    'This password does not match the library.',
                  ),
                )
              setPassword('')
              setBusy(false)
            }
          }}
        >
          <p>
            {t(
              'Вставьте пароль библиотеки, который вы сохранили в менеджере паролей.',
              'Paste the library password you saved in your password manager.',
            )}
          </p>
          <input
            type="password"
            autoComplete="off"
            maxLength={128}
            aria-label={t('Пароль библиотеки', 'Library password')}
            value={password}
            autoFocus
            readOnly={busy}
            onChange={(e) => setPassword(e.target.value)}
          />
          {error && (
            <p className="failed" role="alert">
              {translateMessage(error)}
            </p>
          )}
          <div className="setup-actions">
            <button
              type="button"
              className="secondary"
              disabled={busy}
              onClick={() => {
                setRecover(false)
                setError('')
                setPassword('')
              }}
            >
              {t('Назад', 'Back')}
            </button>
            <button type="submit" className="primary" disabled={busy || !password.trim()}>
              {t('Открыть', 'Unlock')}
            </button>
          </div>
        </form>
      ) : (
        <>
          <p role="status">
            {t(
              'Система не смогла открыть библиотеку. Повторите попытку или используйте сохранённый пароль библиотеки.',
              'The system could not unlock your library. Try again or use the library password you saved.',
            )}
          </p>
          <button type="button" className="secondary recover-library" onClick={() => setRecover(true)}>
            {t('Использовать сохранённый пароль', 'Use saved password')}
          </button>
          <div className="setup-actions">
            <button className="secondary" onClick={act({ op: 'quit' })}>
              {t('Выйти', 'Quit')}
            </button>
            <button className="primary" onClick={retry}>
              {t('Повторить', 'Try again')}
            </button>
          </div>
        </>
      )}
    </div>
  )
}

const backupHint = () =>
  t(
    'Если ещё не сделали этого, сохраните пароль в менеджере паролей. Он понадобится, если система не сможет открыть библиотеку.',
    'Save this password in your password manager if you haven’t already. You’ll need it if the system can’t unlock your library.',
  )

function CopyPassword() {
  const [copied, setCopied] = useState(false)
  const [error, setError] = useState('')
  return (
    <>
      <button
        className="secondary"
        type="button"
        onClick={async () => {
          setError('')
          setCopied(!!(await call<boolean>({ op: 'copyLibraryPassword' }, setError)))
        }}
      >
        {copied ? <Check size={15} /> : <Copy size={15} />}
        {copied ? t('Скопировано', 'Copied') : t('Скопировать пароль', 'Copy password')}
      </button>
      {error && (
        <span role="alert" className="failed">
          {translateMessage(error)}
        </span>
      )}
    </>
  )
}

export function LibraryEncryption({
  s,
  password,
  setPassword,
}: {
  s: Snapshot
  password: string
  setPassword: (value: string) => void
}) {
  const [dialog, open] = useState<'encrypt' | 'decrypt' | 'save' | 'done'>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const plain = s.libraryProtection === 'plain'
  const recovered = s.libraryProtection === 'recovered'
  const action = plain
    ? t('Зашифровать', 'Encrypt')
    : recovered
      ? t('Сохранить на устройстве', 'Save on device')
      : t('Отключить', 'Disable')
  const close = () => {
    if (!busy) {
      open(undefined)
      setError('')
    }
  }
  async function apply() {
    if (busy) return
    setBusy(true)
    setError('')
    let shared = password
    if (plain && dialog === 'encrypt' && (!shared || (s.prefs.repo && s.prefs.encrypted))) {
      shared = (await call<string>({ op: 'libraryPassword' }, setError)) || ''
      if (!shared) {
        setBusy(false)
        return
      }
    }
    const saved = await call<boolean>(
      { op: 'libraryEncryption', enabled: dialog !== 'decrypt', password: shared || undefined },
      setError,
    )
    if (saved) {
      setPassword(dialog === 'decrypt' ? '' : shared)
      open(dialog === 'encrypt' ? 'done' : undefined)
    }
    setBusy(false)
  }
  const system = s.mac
    ? t(
        'macOS может запросить доступ к Связке ключей. Пароль учётной записи видит только macOS.',
        'macOS may request Keychain access. Only macOS sees your account password.',
      )
    : t(
        'Windows защитит пароль с помощью вашей учётной записи.',
        'Windows will protect the password with your user account.',
      )
  return (
    <>
      <h2>{t('Локальная библиотека', 'Local library')}</h2>
      <div className="group library-protection">
        <div className="row">
          <span>
            <strong>
              {plain
                ? t('Без шифрования', 'Unencrypted')
                : t('Библиотека зашифрована', 'Library encrypted')}
            </strong>
            <small>
              {plain
                ? t(
                    'Записи, настройки и ключи API доступны всем, кто может читать папку библиотеки.',
                    'Anyone with access to the library folder can read recordings, settings and API keys.',
                  )
                : recovered
                  ? t(
                      'Библиотека открыта с помощью сохранённого пароля. Сохраните его на устройстве для автоматического входа.',
                      'You used a saved password. Save it on this device to unlock the library automatically.',
                    )
                  : s.mac
                    ? t(
                        'Пароль защищён Связкой ключей macOS. Новый архив GitHub использует тот же пароль.',
                        'macOS Keychain protects the password. A new GitHub archive uses the same password.',
                      )
                    : t(
                        'Пароль защищён вашей учётной записью Windows. Новый архив GitHub использует тот же пароль.',
                        'Your Windows account protects the password. A new GitHub archive uses the same password.',
                      )}
            </small>
          </span>
          <button
            className={plain || recovered ? 'secondary' : 'secondary danger'}
            onClick={() => open(plain ? 'encrypt' : recovered ? 'save' : 'decrypt')}
          >
            {action}
          </button>
        </div>
        {!plain && (
          <div className="row">
            <span>
              <strong>{t('Пароль библиотеки', 'Library password')}</strong>
              <small>{backupHint()}</small>
            </span>
            <CopyPassword />
          </div>
        )}
      </div>
      {dialog && (
        <Modal
          title={
            dialog === 'done'
              ? t('Библиотека зашифрована', 'Library encrypted')
              : dialog === 'encrypt'
                ? t('Зашифровать библиотеку?', 'Encrypt library?')
                : dialog === 'save'
                  ? t('Сохранить пароль на устройстве?', 'Save password on this device?')
                  : t('Отключить шифрование?', 'Disable encryption?')
          }
          close={close}
        >
          <div className="library-encryption">
            {dialog === 'done' ? (
              <>
                <p className="hint">{backupHint()}</p>
                <p className="hint">
                  {t(
                    'Resona очистит буфер обмена через минуту, если его содержимое не изменится.',
                    'Resona will clear the clipboard after one minute if it hasn’t changed.',
                  )}
                </p>
                <div className="actions">
                  <CopyPassword />
                  <button className="primary" onClick={close}>
                    {t('Готово', 'Done')}
                  </button>
                </div>
              </>
            ) : (
              <>
                {dialog === 'encrypt' && (
                  <p className="hint">
                    {t(
                      'Resona зашифрует записи, аудио, настройки и свои копии Markdown паролем библиотеки. Новый архив GitHub использует этот же пароль. После включения его можно скопировать.',
                      'Resona will encrypt recordings, audio, settings and its Markdown copies with the library password. A new GitHub archive uses the same password. You can copy it after enabling encryption.',
                    )}
                  </p>
                )}
                {dialog === 'decrypt' ? (
                  <p className="hint">
                    {t(
                      'Сначала сохраните пароль. Resona расшифрует файлы и удалит локальный ключ. Пароль подключённого зашифрованного архива GitHub сохранится. Записи, токены и ключи API будут доступны всем, кто может читать папку.',
                      'Save the password first. Resona will decrypt the files and remove the local key. A connected encrypted GitHub archive keeps its password. Anyone who can read the folder can access recordings, tokens and API keys.',
                    )}
                  </p>
                ) : (
                  <p className="hint">{system}</p>
                )}
                {dialog !== 'save' && (
                  <p className="hint">
                    {t(
                      'На время преобразования понадобится место ещё для одной копии библиотеки.',
                      'Conversion temporarily needs space for a second copy of the library.',
                    )}
                  </p>
                )}
                {error && (
                  <p className="failed" role="alert">
                    {translateMessage(error)}
                  </p>
                )}
                {busy && <p role="status">{t('Обновляем библиотеку…', 'Updating library…')}</p>}
                <div className="actions">
                  {dialog === 'decrypt' && <CopyPassword />}
                  <button type="button" className="secondary" disabled={busy} onClick={close}>
                    {t('Отмена', 'Cancel')}
                  </button>
                  <button
                    type="button"
                    className={dialog === 'decrypt' ? 'primary danger' : 'primary'}
                    disabled={busy}
                    onClick={apply}
                  >
                    {action}
                  </button>
                </div>
              </>
            )}
          </div>
        </Modal>
      )}
    </>
  )
}
