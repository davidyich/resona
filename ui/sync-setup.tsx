import { useState } from 'react'
import type { Snapshot, ProbeResult } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { repositoryName, validRepository } from '../sync/repository'
import { validCloudflareEndpoint, validLibrary } from '../sync/cloudflare-config'
import { call } from './common'
import { LibraryEncryption } from './library-encryption'
import { ArchiveConnection, type ArchiveDraft } from './archive-connection'
import { ArchivePassword } from './archive-password'
import { SyncActions } from './sync-actions'
import './sync-setup.css'

export function DataSettings({ s }: { readonly s: Snapshot }) {
  const connected = !!(s.prefs.repo && s.keys.token)
  const [draft, setDraft] = useState<ArchiveDraft>({
    mode: connected ? 'existing' : 'new',
    repo: s.prefs.repo,
    syncProvider: s.prefs.syncProvider,
    syncEndpoint: s.prefs.syncEndpoint,
    token: '',
    password: '',
    existingKey: '',
    reuseLocal: false,
    encrypted: s.prefs.encrypted,
    audio: s.prefs.audio,
    interval: connected ? (s.prefs.autoSync ? s.prefs.syncMinutes : 0) : 2,
  })
  const [working, setWorking] = useState(false)
  const [report, setReport] = useState<ProbeResult>()
  const busy = working || s.syncing
  const local = s.libraryProtection !== 'plain'
  const existing = connected || draft.mode === 'existing'
  const shared = draft.encrypted && local && !connected && (!existing || draft.reuseLocal)
  const phrase = shared ? '' : existing ? draft.existingKey : draft.password
  const cloud = draft.syncProvider === 'cloudflare'
  const service = cloud ? 'Cloudflare' : 'GitHub'
  const commonPassword = connected ? s.archivePasswordShared : shared && !existing
  const name = cloud ? draft.repo.trim() : repositoryName(draft.repo)
  const valid =
    (cloud
      ? validLibrary(name) && validCloudflareEndpoint(draft.syncEndpoint)
      : validRepository(name)) &&
    (!!draft.token.trim() || connected) &&
    (!draft.encrypted || shared || !!phrase.trim() || (connected && s.keys.passphrase))
  const changed = !!(
    draft.token.trim() ||
    draft.audio !== s.prefs.audio ||
    draft.interval !== (s.prefs.autoSync ? s.prefs.syncMinutes : 0)
  )
  const error = (message: string) => setReport({ ok: false, message })
  function patch(value: Partial<ArchiveDraft>) {
    setDraft((current) => ({ ...current, ...value }))
    setReport(undefined)
  }
  async function createPassword() {
    if (busy) return
    setWorking(true)
    setReport(undefined)
    try {
      const password = await call<string>({ op: 'libraryPassword' }, error)
      if (password) patch({ password })
    } finally {
      setWorking(false)
    }
  }
  async function submit(action: 'probe' | 'sync' | 'disconnect') {
    if (busy || (action !== 'disconnect' && !valid)) return
    setWorking(true)
    setReport(undefined)
    const keys = {
      ...(draft.token.trim() ? { token: draft.token.trim() } : {}),
      ...(!connected && draft.encrypted && phrase ? { passphrase: phrase } : {}),
    }
    const prefs = {
      syncProvider: draft.syncProvider,
      syncEndpoint: draft.syncEndpoint.trim(),
      repo: name,
      audio: draft.audio,
      encrypted: draft.encrypted,
      autoSync: draft.interval > 0,
      syncMinutes: draft.interval || s.prefs.syncMinutes,
    }
    try {
      switch (action) {
        case 'disconnect':
          await call<boolean>(
            {
              op: 'settings',
              prefs: { repo: '', syncEndpoint: '', autoSync: false, audio: false, encrypted: true },
              keys: { token: '', passphrase: '' },
            },
            error,
          )
          return
        case 'probe': {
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
          return
        }
        case 'sync':
          if (!connected) {
            await call(
              {
                op: 'connectSync',
                ...prefs,
                existing,
                token: draft.token.trim(),
                passphrase: draft.encrypted ? phrase : '',
              },
              error,
            )
            return
          }
          if (changed) {
            if (draft.token.trim()) {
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
            patch({ token: '', existingKey: '' })
            if (draft.interval && !s.prefs.autoSync) return
          }
          await call({ op: 'sync' }, error)
      }
    } finally {
      setWorking(false)
    }
  }
  return (
    <>
      <LibraryEncryption
        s={s}
        disabled={busy}
        password={!existing && draft.encrypted ? draft.password : ''}
        onChange={() => patch({ password: '' })}
      />
      {s.markdownError && !local && (
        <p className="failed" role="alert">
          {t(
            'Изменения сохранены в библиотеке. Не удалось обновить файлы в папке Objects.',
            'Changes were saved in the library. Files in the Objects folder could not be updated.',
          )}
        </p>
      )}
      <section className="sync-settings" aria-labelledby="sync-settings-heading">
        <div className="sync-heading">
          <h2 id="sync-settings-heading">{t('Синхронизация', 'Sync')}</h2>
          <p className="hint">
            {commonPassword
              ? connected
                ? t(
                    `Библиотеку и архив на ${service} защищает один пароль Resona. Скопируйте его в разделе «Защита библиотеки».`,
                    `One Resona password protects your library and your ${service} archive. Copy it under Library protection.`,
                  )
                : t(
                    `Для нового архива на ${service} Resona использует пароль библиотеки. Скопируйте его в разделе «Защита библиотеки».`,
                    `Your new ${service} archive will use your library’s Resona password. Copy it under Library protection.`,
                  )
              : t(
                  'Записи, выбранные модели и промпты синхронизируются. Ключи и пароли остаются на устройстве.',
                  'Recordings, selected models and prompts sync. Keys and passwords stay on this device.',
                )}
          </p>
        </div>
        <div className="group archive-setup">
          <ArchiveConnection draft={draft} connected={connected} busy={busy} patch={patch}>
            {draft.encrypted && !commonPassword && (
              <ArchivePassword
                draft={draft}
                connected={connected}
                local={local}
                hasPassword={s.keys.passphrase}
                busy={busy}
                change={patch}
                create={createPassword}
              />
            )}
          </ArchiveConnection>
          <SyncActions
            cloud={cloud}
            s={s}
            report={report}
            connected={connected}
            busy={busy}
            valid={!!valid}
            changed={changed}
            existing={existing}
            submit={submit}
          />
        </div>
      </section>
    </>
  )
}
