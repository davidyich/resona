import { useEffect, useState } from 'react'
import { Check, Copy } from 'lucide-react'
import type { Snapshot } from '../desktop/domain'
import { t, translateMessage } from '../desktop/i18n'
import { Modal, Toggle, act, call } from './common'

// The OS unlocks a protected library normally. A saved recovery password is only
// requested after system access failed and the user explicitly chose recovery.
export function UnlockLibrary({
  retry,
  preview,
  legacy,
}: {
  retry: () => void
  preview?: boolean
  legacy?: boolean
}) {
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
            const ok = await call<boolean>({ op: 'unlock', password, linkPassword: !!legacy }, setError)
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
            {legacy
              ? t(
                  'Если раньше было два пароля, один раз вставьте пароль локальной библиотеки из основной Resona. Для подключённого зашифрованного архива Resona привяжет пароль синхронизации к библиотеке. Дальше используйте его и для входа, и для агента.',
                  'If you had two passwords, enter the local library password from the regular app once. Resona will link your connected encrypted archive’s password to this library. Use that password for both the library and your agent from now on.',
                )
              : t(
                  'Вставьте пароль Resona. Если вы синхронизируете зашифрованный архив, используйте его пароль.',
                  'Paste your Resona password. If you sync an encrypted archive, use its password.',
                )}
          </p>
          <input
            type="password"
            autoComplete="off"
            maxLength={4096}
            aria-label={t('Пароль Resona', 'Resona password')}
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
              {legacy
                ? t('Открыть и объединить пароли', 'Unlock and link passwords')
                : t('Открыть', 'Unlock')}
            </button>
          </div>
        </form>
      ) : (
        <>
          <p role="status">
            {t(
              'Система не смогла открыть библиотеку. Повторите попытку или используйте сохранённый пароль Resona.',
              'The system could not unlock your library. Try again or use the Resona password you saved.',
            )}
          </p>
          <button type="button" className="secondary recover-library" onClick={() => setRecover(true)}>
            {t('Использовать сохранённый пароль', 'Use saved password')}
          </button>
          <div className="setup-actions">
            <button className="secondary" onClick={act({ op: 'quit' })}>
              {t('Выйти', 'Quit')}
            </button>
            {__RESONA_TEST_TOOLS__ && preview && (
              <button className="secondary" onClick={act({ op: 'switchWorkspace', preview: false })}>
                {t('К тестовой библиотеке', 'Open test library')}
              </button>
            )}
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
    'Сохраните пароль Resona для восстановления библиотеки и подключения других устройств.',
    'Save your Resona password to recover your library and connect other devices.',
  )

export function CopyPassword({
  archive = false,
  value,
  label = t('Скопировать пароль', 'Copy password'),
}: {
  readonly archive?: boolean
  readonly value?: string
  readonly label?: string
}) {
  const [copied, setCopied] = useState(false)
  useEffect(() => {
    if (!copied) return
    const id = setTimeout(() => setCopied(false), 2400)
    return () => clearTimeout(id)
  }, [copied])
  const [error, setError] = useState('')
  return (
    <>
      <button
        className="secondary"
        type="button"
        onClick={async () => {
          setError('')
          setCopied(
            !!(await call<boolean>(
              archive
                ? { op: 'copyPhrase', ...(value ? { value } : {}) }
                : { op: 'copyLibraryPassword' },
              setError,
            )),
          )
        }}
      >
        {copied ? <Check size={15} /> : <Copy size={15} />}
        {copied ? t('Скопировано', 'Copied') : label}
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
  onChange,
  disabled,
}: {
  s: Snapshot
  password: string
  onChange: () => void
  disabled: boolean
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
    const saved = await call<boolean>(
      {
        op: 'libraryEncryption',
        enabled: dialog !== 'decrypt',
        password: dialog === 'encrypt' && password ? password : undefined,
      },
      setError,
    )
    if (saved) {
      onChange()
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
      <h2>{t('Защита библиотеки', 'Library protection')}</h2>
      <div className="group library-protection">
        <div className="row">
          <span>
            <strong>{t('На этом устройстве', 'On this device')}</strong>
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
                        'Файлы библиотеки зашифрованы. Пароль хранится в Связке ключей macOS.',
                        'Library files are encrypted. The password is stored in macOS Keychain.',
                      )
                    : t(
                        'Файлы библиотеки зашифрованы. Пароль защищает ваша учётная запись Windows.',
                        'Library files are encrypted. Your Windows account protects the password.',
                      )}
            </small>
          </span>
          {recovered ? (
            <button className="secondary" disabled={disabled || busy} onClick={() => open('save')}>
              {action}
            </button>
          ) : (
            <Toggle
              label={t('На этом устройстве', 'On this device')}
              checked={!plain}
              disabled={disabled || busy}
              onChange={() => open(plain ? 'encrypt' : 'decrypt')}
            />
          )}
        </div>
        {!plain && (
          <div className="row">
            <span>
              <strong>{t('Пароль Resona', 'Resona password')}</strong>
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
                      'Записи, расшифровки и объекты больше нельзя будет открывать как обычные файлы вне Resona. Приложение также зашифрует настройки. После включения сохраните пароль Resona.',
                      'You will no longer be able to open recordings, transcripts or objects as ordinary files outside Resona. Settings will also be encrypted. Save the Resona password after enabling encryption.',
                    )}
                  </p>
                )}
                {dialog === 'decrypt' ? (
                  <p className="hint">
                    {t(
                      'Сначала сохраните пароль. Resona расшифрует файлы и удалит локальный ключ. Пароль подключённого зашифрованного архива сохранится. Записи, токены и ключи API будут доступны всем, кто может читать папку.',
                      'Save the password first. Resona will decrypt the files and remove the local key. A connected encrypted archive keeps its password. Anyone who can read the folder can access recordings, tokens and API keys.',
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
