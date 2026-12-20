import type { ReactNode } from 'react'
import { CircleHelp } from 'lucide-react'
import { t } from '../desktop/i18n'
import { repositoryName } from '../sync/repository'
import { Toggle } from './common'
import { Segments, Select } from './controls'

export type ArchiveDraft = {
  readonly syncProvider: 'github' | 'cloudflare'
  readonly syncEndpoint: string
  readonly mode: 'new' | 'existing'
  readonly repo: string
  readonly token: string
  readonly password: string
  readonly existingKey: string
  readonly reuseLocal: boolean
  readonly encrypted: boolean
  readonly audio: boolean
  readonly interval: number
}

function Help({ hint, href }: { readonly hint: string; readonly href: string }) {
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

export function ArchiveConnection({
  draft,
  connected,
  busy,
  patch,
  children,
}: {
  readonly draft: ArchiveDraft
  readonly connected: boolean
  readonly busy: boolean
  readonly patch: (value: Partial<ArchiveDraft>) => void
  readonly children: ReactNode
}) {
  const existing = connected || draft.mode === 'existing'
  const encryptionLabel = existing
    ? t('Архив зашифрован', 'Encrypted archive')
    : t('Шифровать архив', 'Encrypt archive')
  const cloud = draft.syncProvider === 'cloudflare'
  const name = cloud ? draft.repo.trim() : repositoryName(draft.repo)
  const repoHint = existing
    ? t(
        'Вставьте ссылку или owner/repo приватного архива с первого устройства.',
        'Paste the URL or owner/repo of the private archive from your first device.',
      )
    : t(
        'Создайте пустой приватный репозиторий GitHub: выберите Private. Вставьте ссылку или owner/repo.',
        'Create an empty GitHub repository and select Private. Paste its URL or owner/repo.',
      )
  const tokenHint = t(
    'Создайте Fine-grained personal access token. В Repository access выберите Only select repositories и только приватный архив. В Permissions → Contents выберите Read and write. Metadata добавится автоматически. Остальные права не нужны. Нажмите Generate token и вставьте токен сюда.',
    'Create a fine-grained personal access token. Under Repository access choose Only select repositories and your private archive. Under Permissions set Contents to Read and write. Metadata is automatic. Leave other permissions off. Click Generate token and paste it here.',
  )
  return (
    <>
      <div className="archive-mode">
        <Segments
          label={t('Сервис синхронизации', 'Sync service')}
          options={[
            { id: 'github', label: 'GitHub' },
            { id: 'cloudflare', label: 'Cloudflare' },
          ]}
          value={draft.syncProvider}
          disabled={busy || connected}
          onChange={(syncProvider) => patch({ syncProvider, repo: '', token: '' })}
        />
      </div>
      {cloud && (
        <p className="hint">
          {t(
            'Свой Cloudflare Worker и R2. Инструкция развёртывания — в руководстве, раздел «Синхронизация Cloudflare».',
            'Your own Cloudflare Worker and R2. Deployment instructions are in the guide under “Cloudflare sync”.',
          )}
        </p>
      )}
      {!connected && (
        <div className="archive-mode">
          <Segments
            label={t('Архив', 'Archive')}
            options={[
              { id: 'new', label: t('Новый архив', 'New archive') },
              { id: 'existing', label: t('Существующий', 'Existing archive') },
            ]}
            value={draft.mode}
            disabled={busy}
            onChange={(mode) => patch({ mode })}
          />
          <p className="hint">
            {existing
              ? t(
                  'Подключите архив с другого устройства. Записи объединятся с этой библиотекой.',
                  'Connect an archive from another device. Its recordings will be combined with this library.',
                )
              : cloud
                ? t(
                    'Укажите пустую библиотеку на своём Worker. Resona создаст в ней архив.',
                    'Choose an empty library on your Worker. Resona will create an archive there.',
                  )
                : t(
                    'Укажите пустой приватный репозиторий. Resona создаст в нём архив этой библиотеки.',
                    'Choose an empty private repository. Resona will create an archive of this library there.',
                  )}
          </p>
        </div>
      )}
      <div className="sync-block sync-connection">
        {cloud && (
          <label className="sync-input sync-endpoint">
            <span>{t('Адрес Worker', 'Worker endpoint')}</span>
            <span className="sync-input-control">
              <input
                aria-label={t('Адрес Worker', 'Worker endpoint')}
                readOnly={connected}
                disabled={busy}
                spellCheck={false}
                autoCorrect="off"
                placeholder="https://resona-sync.example.workers.dev"
                value={draft.syncEndpoint}
                onChange={(e) => patch({ syncEndpoint: e.target.value })}
              />
            </span>
          </label>
        )}
        <label className="sync-input">
          <span>{cloud ? t('ID библиотеки', 'Library ID') : t('Репозиторий', 'Repository')}</span>
          <span className="sync-input-control">
            <input
              aria-label={
                cloud ? t('ID библиотеки', 'Library ID') : t('Репозиторий GitHub', 'GitHub repository')
              }
              readOnly={connected}
              disabled={busy}
              spellCheck={false}
              autoCorrect="off"
              placeholder={cloud ? 'my-library' : 'owner/repo'}
              value={draft.repo}
              onChange={(e) =>
                patch({
                  repo:
                    !cloud && e.target.value.includes('github.com')
                      ? repositoryName(e.target.value)
                      : e.target.value,
                })
              }
              onBlur={() => patch({ repo: name })}
            />
            {!cloud && (
              <Help href={existing ? 'https://github.com' : 'https://github.com/new'} hint={repoHint} />
            )}
          </span>
        </label>
        <label className="sync-input">
          <span>{t('Токен', 'Token')}</span>
          <span className="sync-input-control">
            <input
              aria-label={cloud ? 'Cloudflare Worker token' : 'GitHub token'}
              disabled={busy}
              type="password"
              autoComplete="new-password"
              placeholder={
                connected
                  ? t('Сохранён · введите для замены', 'Saved · type to replace')
                  : cloud
                    ? t('Вставьте токен библиотеки', 'Paste your library token')
                    : t('Вставьте токен GitHub', 'Paste your GitHub token')
              }
              value={draft.token}
              onChange={(e) => patch({ token: e.target.value })}
            />
            {!cloud && (
              <Help href="https://github.com/settings/personal-access-tokens/new" hint={tokenHint} />
            )}
          </span>
        </label>
      </div>
      {connected && !draft.encrypted && (
        <p className="hint">
          {t('Архив хранится без шифрования.', 'The archive is stored without encryption.')}
        </p>
      )}
      {!connected && (
        <div className="row">
          <span>
            <strong>{encryptionLabel}</strong>
            <small>
              {existing
                ? t(
                    'Выберите тот же режим, что и на первом устройстве.',
                    'Choose the same encryption setting as on your first device.',
                  )
                : t(
                    'Защищать записи и настройки паролем перед отправкой на сервер.',
                    'Protect recordings and settings with a password before sending them to the server.',
                  )}
            </small>
          </span>
          <Toggle
            label={encryptionLabel}
            checked={draft.encrypted}
            disabled={busy}
            onChange={(encrypted) => patch({ encrypted })}
          />
        </div>
      )}
      {children}
      <div className="sync-block sync-options">
        <div className="sync-line sync-interval">
          <span>{t('Автосинхронизация', 'Auto-sync')}</span>
          <Select
            aria-label={t('Автосинхронизация', 'Auto-sync')}
            disabled={busy}
            value={draft.interval}
            onChange={(e) => patch({ interval: Number(e.target.value) })}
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
            checked={draft.audio}
            disabled={busy}
            onChange={(audio) => patch({ audio })}
          />
        </div>
      </div>
    </>
  )
}
