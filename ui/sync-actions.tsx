import { useState } from 'react'
import { CircleHelp, Copy, RefreshCw, Unplug } from 'lucide-react'
import type { Snapshot, ProbeResult } from '../desktop/domain'
import { t, translateMessage } from '../desktop/i18n'
import { Modal, toast } from './common'
import { Spinner } from './spinner'

export function SyncActions({
  cloud = false,
  s,
  report,
  connected,
  busy,
  valid,
  changed,
  existing,
  submit,
}: {
  readonly cloud?: boolean
  readonly s: Snapshot
  readonly report?: ProbeResult
  readonly connected: boolean
  readonly busy: boolean
  readonly valid: boolean
  readonly changed: boolean
  readonly existing: boolean
  readonly submit: (action: 'probe' | 'sync' | 'disconnect') => Promise<void>
}) {
  const [guide, expand] = useState(false)
  const [disconnecting, disconnect] = useState(false)
  const prompt = t(
    'Помоги читать мой архив Resona без записи в него. Проверь Git и Node.js 22.18 или новее. Используй локальный клон приватного архива с доступом только на чтение и скрипт из репозитория davidyich/resona. Запусти node sync/read.mjs --repo "<путь к клону архива>". Пароль я введу сам в терминале или передам через RESONA_PASSPHRASE из менеджера паролей. Не запрашивай секреты в чате, не печатай их и не сохраняй в файлы. Покажи только число доступных записей.',
    'Help me read my Resona archive without writing to it. Check for Git and Node.js 22.18 or later. Use a read-only local clone of the private archive and the reader from davidyich/resona. Run node sync/read.mjs --repo "<archive clone path>". I will enter the password in the terminal or provide RESONA_PASSPHRASE through my password manager. Never request secrets in chat, print them or save them to files. Show only the number of available recordings.',
  )

  return (
    <>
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
                'Записи останутся на компьютере и на сервере. Токен будет удалён с устройства. Сохраните пароль Resona перед отключением.',
                'Recordings stay on this computer and the server. The token will be removed from this device. Save the Resona password before disconnecting.',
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
                {t('Отключить синхронизацию', 'Disconnect sync')}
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
              <button className="primary" disabled={busy || !valid} onClick={() => void submit('sync')}>
                {busy ? <Spinner size={15} /> : <RefreshCw size={15} />}
                {busy
                  ? t('Подождите…', 'Working…')
                  : connected
                    ? changed
                      ? t('Сохранить и синхронизировать', 'Save and sync')
                      : t('Синхронизировать', 'Sync')
                    : existing
                      ? t('Подключить архив', 'Connect archive')
                      : t('Создать архив', 'Create archive')}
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
            {cloud ? (
              <p>
                {t(
                  'На другом устройстве выберите «Данные» → «Синхронизация» → Cloudflare → «Существующий». Введите тот же адрес Worker, ID библиотеки, её токен и пароль Resona. Для локального агента включите CLI в разделе «Анализ». Скрипт sync/read.mjs работает только с архивами GitHub.',
                  'On another device, choose Data → Sync → Cloudflare → Existing archive. Enter the same Worker endpoint, library ID, library token and Resona password. For a local agent, enable the CLI in Analysis. The sync/read.mjs script supports GitHub archives only.',
                )}
              </p>
            ) : (
              <>
                <p>
                  {t(
                    'На другом компьютере откройте «Данные» → «Синхронизация» → GitHub → «Существующий». Вставьте адрес репозитория, токен для него и пароль Resona. Записи объединятся; разные версии сохранятся отдельно. Git и GitHub CLI не нужны.',
                    'On your other computer, open Data → Sync → GitHub → Existing archive. Enter the repository URL, a token for it and the Resona password. Recordings are combined; divergent versions stay separate. Git and GitHub CLI are not required.',
                  )}
                </p>
                <p>
                  {t(
                    'Для локального агента включите CLI в разделе «Анализ». Для чтения отдельной копии архива передайте агенту эту инструкцию.',
                    'For a local agent, enable the CLI in Analysis settings. For a separate copy of the archive, share these instructions with the agent.',
                  )}
                </p>
                <p>{prompt}</p>
              </>
            )}
            <div className="actions">
              {!cloud && (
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
              )}
              <button className="primary" onClick={() => expand(false)}>
                {t('Готово', 'Done')}
              </button>
            </div>
          </div>
        </Modal>
      )}
    </>
  )
}
