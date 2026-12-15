import { dictationChoices, modelRating, meetingChoices } from './model-accuracy'
import { StartupSettings } from './startup-settings'
import { LibraryFolder, DataRemoval } from './library-settings'
import { DictationCleanupSettings } from './dictation-cleanup-settings'
import { SummarySettings, Reasoning } from './summary-settings'
import { Spinner } from './spinner'
import { DataSettings } from './sync-setup'
import { AccessGuide, type AccessKind } from './access-guide'
import { keyPrivacyLabel } from '../desktop/key-access'
import './access-permissions.css'
import { Appearance } from './appearance'
import { PromptField } from './prompt-field'
import { TopicTypes } from './topic-types'
import { SectionOrder } from './section-order'
import {
  isDefaultSummaryPrompt,
  analysisPromptFor,
  t,
  uiLanguage,
  locale,
  summaryPromptFor,
  translateMessage,
} from '../desktop/i18n'
import { DictationBindings, Shortcut } from './shortcut'
import { Select } from './controls'
import { useEffect, useRef, useState, type ReactNode } from 'react'
import {
  Check,
  X,
  Mic,
  Volume2,
  VolumeX,
  Keyboard,
  Download,
  RefreshCw,
  Trash2,
  CircleAlert,
  CircleHelp,
  AudioLines,
  Link2,
} from 'lucide-react'
import { defaults } from '../desktop/domain'
import { mergeProviderPreferences } from '../desktop/provider-settings'
import type { AccessState, Probe, ProbeResult } from '../desktop/domain'
import type { Snapshot, Preferences, Secrets, Provider, Model } from '../desktop/domain'
import { ModelDownloadProgress } from './model-download-progress'
import { IconButton, Modal, Toggle, act, call, toast, modelNames, modelSize, providers } from './common'
export const settingsTabs = {
  get access() {
    return t('Система', 'System')
  },
  get appearance() {
    return t('Оформление', 'Appearance')
  },
  get sections() {
    return t('Разделы', 'Sections')
  },
  get voice() {
    return t('Голос', 'Voice')
  },
  get ai() {
    return t('Анализ', 'Analysis')
  },
  get storage() {
    return t('Данные', 'Data')
  },
}
export type SettingsTab = keyof typeof settingsTabs
type SpeechKind = 'dictation' | 'meeting'
type ModelChoice = { kind: SpeechKind; id: Preferences[SpeechKind] }
function localModels(): [Model, string][] {
  return [
    [
      'gigaam4',
      t(
        'Встречи и диктовка на русском и английском · Q8',
        'Meetings and dictation in Russian and English · Q8',
      ),
    ],
    ['gigaam', t('Встречи и диктовка на русском · Q8', 'Russian meetings and dictation · Q8')],
    [
      'whisperTurbo',
      t(
        'Large v3 Turbo · Быстрая расшифровка встреч · Q5',
        'Large v3 Turbo · Fast meeting transcription · Q5',
      ),
    ],
    [
      'whisperSmall',
      t(
        'Для встреч на компьютерах с небольшим объёмом памяти · Q8',
        'Meetings on low-memory devices · Q8',
      ),
    ],
    ['whisper', t('Для многоязычных встреч · Q8', 'Multilingual meetings · Q8')],
    [
      'parakeet',
      t(
        'Диктовка на русском, английском и других языках · Q8',
        'Dictation in Russian, English and other languages · Q8',
      ),
    ],
  ]
}

function Row({ title, sub, children }: { title: string; sub?: ReactNode; children: ReactNode }) {
  return (
    <div className="row">
      <span>
        <strong>{title}</strong>
        {sub && <small>{sub}</small>}
      </span>
      {children}
    </div>
  )
}
function AppLocation({ disabled }: { disabled: boolean }) {
  const [moving, setMoving] = useState(false)
  async function move() {
    setMoving(true)
    if (!(await call<boolean>({ op: 'moveToApplications' }))) {
      setMoving(false)
      toast(
        t(
          'Перенесите Resona.app в «Программы» через Finder и откройте оттуда.',
          'Move Resona.app to Applications in Finder and open it there.',
        ),
      )
    }
  }
  return (
    <div className="app-location row">
      <span>
        <strong>{t('Resona запущена вне «Программ»', 'Resona is running outside Applications')}</strong>
        <small>
          {t(
            'Перенесите приложение перед настройкой разрешений. Оно откроется заново.',
            'Move the app before granting permissions. It will reopen in Applications.',
          )}
        </small>
      </span>
      <button className="secondary" disabled={moving || disabled} onClick={move}>
        {t('Перенести', 'Move')}
      </button>
    </div>
  )
}
export function Access({
  s,
  done,
  onListen,
}: {
  s: AccessState
  done?: () => void
  onListen?: (listen: boolean) => void
}) {
  const first = !!done
  const locked = 'phase' in s && s.phase === 'locked'
  const [checking, set] = useState(false),
    [checked, finish] = useState(false)
  const [guide, showGuide] = useState<AccessKind | 'help'>()
  const [attempted, setAttempted] = useState<AccessKind>()
  const [requesting, setRequesting] = useState(false)
  const [devices, setDevices] = useState<{ id: string; name: string }[]>([])
  useEffect(() => {
    if (s.mac) return
    let active = true
    void call<typeof devices>({ op: 'microphones' }).then((list) => {
      if (active && list) setDevices(list)
    })
    return () => {
      active = false
    }
  }, [s.mac])
  const pending = checking || requesting
  useEffect(() => {
    if (!s.mac || s.outsideApplications || pending) return
    // macOS can apply an authorization after the window regains focus.
    // Limit retries to this panel and cancel them as soon as the listener starts.
    const timers: number[] = []
    function clear() {
      for (const id of timers.splice(0)) clearTimeout(id)
    }
    function recheck() {
      clear()
      const waiting =
        s.prefs.listen !== false && !s.permissions.hook && s.permissions.issue !== 'failed'
      for (const delay of waiting ? [500, 1800] : [650])
        timers.push(
          window.setTimeout(() => {
            if (document.hasFocus()) void call({ op: 'permissions' })
          }, delay),
        )
    }
    recheck()
    window.addEventListener('focus', recheck)
    return () => {
      clear()
      window.removeEventListener('focus', recheck)
    }
  }, [s.mac, s.outsideApplications, pending, s.prefs.listen, s.permissions.hook, s.permissions.issue])
  async function allow(what: AccessKind) {
    setRequesting(true)
    try {
      await call({ op: 'access', what })
      if (s.mac) setAttempted(what)
    } finally {
      setRequesting(false)
    }
  }
  const help = !first && s.mac && (
    <IconButton
      label={t('Помощь с доступом', 'Permission help')}
      disabled={pending}
      onClick={() => showGuide('help')}
    >
      <CircleHelp size={16} />
    </IconButton>
  )
  const fields = [
    {
      id: 'mic',
      label: t('Микрофон', 'Microphone'),
      hint: t('Ваш голос', 'Your voice'),
      Icon: Mic,
    },
    {
      id: 'system',
      label: t('Системный звук', 'System audio'),
      hint: t('Звук приложений и собеседников', 'App audio and other voices'),
      Icon: Volume2,
    },
    {
      id: 'keys',
      label: locked ? t('Вставка текста', 'Text insertion') : t('Диктовка', 'Dictation'),
      hint:
        s.prefs.listen === false
          ? t('Включите диктовку ниже', 'Enable dictation below')
          : s.permissions.issue === 'input'
            ? t('Нужен мониторинг ввода', 'Allow Input Monitoring')
            : s.permissions.issue === 'failed'
              ? t('Не удалось запустить обработчик клавиш', 'The shortcut listener could not start')
              : s.mac && !s.permissions.keys
                ? keyPrivacyLabel(s.permissions.keyPane)
                : t('Вставка текста', 'Insert text'),
      Icon: Keyboard,
    },
  ] as const
  const needsInstallation =
    s.mac &&
    s.outsideApplications &&
    fields.some(({ id }) =>
      id === 'keys'
        ? s.prefs.listen !== false && !s.permissions.hook
        : !s.verified[id] && s.permissions[id] !== 'granted',
    )
  async function check(onError?: (message: string) => void) {
    set(true)
    finish(false)
    await call({ op: 'check' }, onError)
    set(false)
    finish(true)
  }
  return (
    <div className={first ? 'welcome access-permissions' : 'permissions access-permissions'}>
      {first && (
        <>
          <h1>{t('Разрешения', 'Permissions')}</h1>
          <p>
            {t(
              'Проверка звука необязательна. Перезапустите Resona, если система попросит.',
              'The audio test is optional. Restart Resona if prompted.',
            )}
          </p>
        </>
      )}
      {!first && (
        <div className="settings-title">
          <h2>
            {s.mac
              ? t('Разрешения системы', 'System permissions')
              : t('Проверка устройств', 'Device check')}
          </h2>
          {help}
        </div>
      )}
      {needsInstallation && (
        <div className="group install-notice">
          <AppLocation disabled={pending} />
        </div>
      )}
      <div className="group permission-list">
        {fields.map(({ id, label, hint, Icon }) => {
          const verified = id === 'keys' ? s.permissions.hook : s.signal[id]
          const silent = id !== 'keys' && s.verified[id] && !s.signal[id]
          const allowed = id === 'keys' ? s.permissions.keys : s.permissions[id] === 'granted'
          const unavailable = !s.mac && id !== 'keys' && checked && !s.verified[id]
          return (
            <div key={id} className="permission-item">
              <div className="permission row">
                <span className="icon-chip" aria-hidden>
                  <Icon size={20} />
                </span>
                <span>
                  <strong>{label}</strong>
                  <small>{unavailable ? t('Недоступно', 'Unavailable') : hint}</small>
                </span>
                <div className="permission-actions">
                  {id === 'keys' && s.prefs.listen === false ? (
                    <span className="muted">{t('Выключена', 'Off')}</span>
                  ) : silent ? (
                    <span className="good silent">
                      <VolumeX size={15} /> {t('Тишина', 'Silent')}
                    </span>
                  ) : verified || (allowed && id !== 'keys') ? (
                    <span className="good">
                      <Check size={15} />
                      {verified
                        ? id === 'keys'
                          ? locked
                            ? t('Доступ есть', 'Allowed')
                            : t('Работает', 'Working')
                          : t('Слышно', 'Audio detected')
                        : t('Доступ есть', 'Allowed')}
                    </span>
                  ) : unavailable ? (
                    <button className="secondary" disabled={pending} onClick={() => void allow(id)}>
                      {id === 'mic'
                        ? t('Доступ к микрофону', 'Microphone access')
                        : t('Настройки звука', 'Sound settings')}
                    </button>
                  ) : !s.mac && id !== 'keys' ? (
                    <span className="muted">{t('Не проверено', 'Not checked')}</span>
                  ) : (
                    <button
                      className="secondary"
                      disabled={pending || s.outsideApplications}
                      onClick={() => void allow(id)}
                    >
                      {id === 'keys' && (allowed || s.permissions.issue === 'failed')
                        ? t('Проверить', 'Check')
                        : s.mac
                          ? t('Разрешить', 'Allow')
                          : t('Настроить', 'Set up')}
                    </button>
                  )}
                </div>
              </div>
              {(attempted === id || (id === 'keys' && s.mac && !first && !!s.permissions.issue)) &&
                !s.outsideApplications &&
                !pending &&
                !verified &&
                !silent &&
                !allowed &&
                (id !== 'keys' || (s.prefs.listen !== false && s.permissions.issue !== 'failed')) && (
                  <button className="quiet permission-recovery" onClick={() => showGuide(id)}>
                    {t('Доступ уже включён в macOS?', 'Already enabled in macOS?')}
                  </button>
                )}
            </div>
          )
        })}
      </div>
      {!s.mac && (
        <Row title={t('Микрофон', 'Microphone')}>
          <Select
            aria-label={t('Микрофон', 'Microphone')}
            value={s.prefs.micId ?? ''}
            disabled={pending}
            onChange={(event) => void call({ op: 'microphone', id: event.target.value })}
          >
            <option value="">{t('Системный по умолчанию', 'System default')}</option>
            {s.prefs.micId && !devices.some((device) => device.id === s.prefs.micId) && (
              <option value={s.prefs.micId} disabled>
                {t('Устройство недоступно', 'Device unavailable')}
              </option>
            )}
            {devices.map((device) => (
              <option key={device.id} value={device.id}>
                {device.name}
              </option>
            ))}
          </Select>
        </Row>
      )}
      <div className="sound-test">
        <p role="status">
          {checked && !checking
            ? !s.verified.mic || !s.verified.system
              ? t(
                  'Проверьте настройки недоступных устройств.',
                  'Check the settings for unavailable devices.',
                )
              : s.signal.mic && s.signal.system
                ? t('Оба источника слышны.', 'Both sources are audible.')
                : !s.signal.system
                  ? t(
                      'Звук приложений не обнаружен. Включите музыку или видео.',
                      'No app audio detected. Play music or a video.',
                    )
                  : t(
                      'Голос не обнаружен. Скажите пару слов при проверке.',
                      'No voice detected. Speak during the test.',
                    )
            : t(
                'Скажите пару слов и включите музыку для проверки.',
                'Say a few words and play music to test.',
              )}
        </p>
        <button className="secondary" onClick={() => check()} disabled={pending}>
          {checking ? <Spinner /> : <RefreshCw />}
          {checking ? t('Проверяем', 'Checking') : t('Проверить звук', 'Check audio')}
        </button>
      </div>
      {onListen && (
        <>
          <h2>{t('Диктовка', 'Dictation')}</h2>
          <div className="group">
            <Row title={t('Диктовка в любом приложении', 'Dictation in any app')}>
              <Toggle
                checked={!!s.prefs.listen}
                onChange={onListen}
                label={t('Диктовка', 'Dictation')}
              />
            </Row>
          </div>
        </>
      )}
      {!locked && s.prefs.listen !== false && (
        <DictationBindings
          hotkey={s.prefs.hotkey}
          handsFreeHotkey={s.prefs.handsFreeHotkey}
          mac={s.mac}
          native={s.permissions.keys}
          disabled={pending}
          change={(mode, value) => void call({ op: 'dictationShortcut', mode, value })}
        />
      )}
      {!locked && s.mac && s.prefs.listen !== false && (
        <div className="fn-advice hint">
          <span>
            {t(
              'В настройках клавиатуры для Fn или клавиши глобуса выберите «Действие не требуется».',
              'In Keyboard settings, set the Fn or Globe key action to “Do Nothing”.',
            )}
          </span>
          <button className="secondary" disabled={pending} onClick={act({ op: 'keyboardSettings' })}>
            <Keyboard size={15} />
            {t('Клавиатура', 'Keyboard')}
          </button>
        </div>
      )}
      {guide && (
        <AccessGuide
          s={s}
          recover={guide === 'help' ? undefined : guide}
          check={check}
          checking={checking}
          close={() => showGuide(undefined)}
        />
      )}
      {first ? (
        <button className="primary big" onClick={done}>
          {t('Продолжить', 'Continue')}
        </button>
      ) : null}
    </div>
  )
}
export function Settings({
  s,
  tab,
  select,
}: {
  s: Snapshot
  tab: SettingsTab
  select: (t: SettingsTab) => void
}) {
  const [draft, set] = useState(s.prefs),
    [keys, change] = useState<Partial<Secrets>>({})
  const [testing, test] = useState<Probe>()
  const [managingTypes, manageTypes] = useState(false)
  const [removing, askRemoval] = useState<Model>()
  const [download, askDownload] = useState<ModelChoice & { bytes: number }>()
  const [waiting, setWaiting] = useState<Partial<Pick<Preferences, SpeechKind>>>({})
  const resetVersion = useRef(0)
  useEffect(() => {
    // A microphone choice from the recorder applies immediately, even with other edits pending.
    set((draft) => (draft.micId === s.prefs.micId ? draft : { ...draft, micId: s.prefs.micId }))
  }, [s.prefs.micId])
  useEffect(() => {
    set((draft) => ({ ...draft, hotkey: s.prefs.hotkey, handsFreeHotkey: s.prefs.handsFreeHotkey }))
  }, [s.prefs.hotkey, s.prefs.handsFreeHotkey])
  const [outcome, show] = useState<ProbeResult & { target: Probe }>()
  const generation = useRef(0)
  const tabs = useRef<HTMLDivElement>(null)
  const language = uiLanguage()
  useEffect(() => {
    const strip = tabs.current
    if (!strip) return

    const revealActive = () => {
      strip
        .querySelector('[aria-pressed="true"]')
        ?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
    }

    revealActive()
    const resize = new ResizeObserver(revealActive)
    resize.observe(strip)
    return () => resize.disconnect()
  }, [tab, language])
  useEffect(() => {
    const strip = tabs.current
    if (!strip) return

    const scrollTabs = (event: WheelEvent) => {
      if (event.ctrlKey || event.shiftKey || event.deltaX || !event.deltaY) return
      const max = strip.scrollWidth - strip.clientWidth
      if (event.deltaY < 0 ? strip.scrollLeft <= 0 : strip.scrollLeft >= max - 1) return
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? strip.clientWidth : 1
      event.preventDefault()
      strip.scrollLeft += event.deltaY * unit
    }

    strip.addEventListener('wheel', scrollTabs, { passive: false })
    return () => strip.removeEventListener('wheel', scrollTabs)
  }, [])
  const defaultAnalysisPrompt = analysisPromptFor(uiLanguage())
  const defaultPrompt = summaryPromptFor(uiLanguage())
  const standardPrompt = isDefaultSummaryPrompt
  const prompt = standardPrompt(draft.summaryPrompt) ? defaultPrompt : draft.summaryPrompt
  function editable(prefs: Preferences) {
    const {
      uiLanguage: language,
      topicStyles,
      hotkey,
      handsFreeHotkey,
      listen,
      theme,
      accent,
      glass,
      pinned,
      voiceNotesEnabled,
      quitToTray,
      repo,
      autoSync,
      syncMinutes,
      audio,
      encrypted,
      ...rest
    } = prefs
    return {
      ...rest,
      summaryPrompt: standardPrompt(rest.summaryPrompt) ? defaultPrompt : rest.summaryPrompt,
    }
  }
  function invalidate() {
    generation.current++
    show(undefined)
  }
  function changeKey(id: keyof Secrets, value: string) {
    invalidate()
    change({ ...keys, [id]: value })
  }
  async function probe(target: Probe) {
    const version = generation.current
    test(target)
    show(undefined)
    try {
      const answer = await call<ProbeResult>({
        op: 'probe',
        target,
        prefs: { ...draft, uiLanguage: uiLanguage(), summaryPrompt: prompt },
        keys,
      })
      if (answer && version === generation.current) show({ ...answer, target })
    } finally {
      test(undefined)
    }
  }
  function probeButton(target: Probe) {
    const running = testing === target
    const service =
      target === 'provider' || target === 'assistant' || target === 'github' || target === 'cleanup'
    const Icon = running ? Spinner : service ? Link2 : AudioLines
    const label =
      target === 'github'
        ? t('Проверить подключение', 'Test connection')
        : target === 'provider'
          ? t('Проверить модель анализа', 'Test analysis model')
          : target === 'assistant'
            ? t('Проверить модель чата', 'Test chat model')
            : target === 'cleanup'
              ? t('Проверить скорость правки диктовки', 'Test dictation cleanup speed')
              : t('Проверить ', 'Test ') + modelNames[target]
    return (
      <button
        aria-label={label}
        data-hint={
          target === 'cleanup'
            ? t('Замерить время ответа на тестовой фразе', 'Measure response time on a sample phrase')
            : target === 'provider' || target === 'assistant'
              ? t('Короткий запрос без ваших записей', 'Sends a short request without your recordings')
              : service
                ? undefined
                : target === 'openai'
                  ? t('Отправить тестовую фразу в OpenAI', 'Send a sample phrase to OpenAI')
                  : t('Проверить на тестовой записи', 'Test with a sample recording')
        }
        className="secondary probe"
        disabled={!!testing || (target === 'github' && s.syncing)}
        onClick={() => probe(target)}
      >
        <Icon size={15} />
        {running ? t('Проверяем…', 'Testing…') : target === 'github' ? label : t('Проверить', 'Test')}
      </button>
    )
  }
  function report(target: Probe) {
    const visible = outcome?.target === target
    return (
      <div className={'unfold' + (visible ? ' opened' : '')} role="status">
        <div>
          {visible && (
            <p className={'check-result ' + (outcome.ok ? 'passed' : 'failed')}>
              {outcome.ok ? <Check size={16} /> : <CircleAlert size={16} />}
              {translateMessage(outcome.message)}
            </p>
          )}
        </div>
      </div>
    )
  }
  const [saving, setSaving] = useState(false)
  const [devices, setDevices] = useState<{ name: string; id: string }[]>([])
  useEffect(() => {
    if (tab !== 'voice') return
    function refresh() {
      void call<typeof devices>({ op: 'microphones' }).then((d) => {
        if (d) setDevices(d)
      })
    }
    refresh()
    window.addEventListener('focus', refresh)
    return () => window.removeEventListener('focus', refresh)
  }, [tab])
  const patch = (p: Partial<Preferences>) => {
    invalidate()
    set((current) => ({ ...current, ...p }))
  }
  const changed =
    Object.keys(keys).length > 0 ||
    JSON.stringify(editable(s.prefs)) !== JSON.stringify(editable(draft))
  async function save() {
    setSaving(true)
    const success = await call<boolean>({ op: 'settings', prefs: editable(draft), keys })
    if (success) {
      change({})
      toast(t('Настройки сохранены', 'Settings saved'))
    }
    setSaving(false)
  }
  function secret(id: keyof Secrets, label: string, action: ReactNode) {
    const exists = s.keys[id] && keys[id] === undefined
    return (
      <div className="field">
        {label}
        <span className="secret">
          <input
            type="password"
            autoComplete="new-password"
            placeholder={
              exists
                ? t('Сохранён · введите для замены', 'Saved · enter a replacement')
                : t('Не задан', 'Not set')
            }
            value={keys[id] ?? ''}
            aria-label={label}
            onChange={(e) => changeKey(id, e.target.value)}
          />
          {action}
          {s.keys[id] && (
            <IconButton
              label={t('Удалить при сохранении', 'Remove on save')}
              onClick={() => changeKey(id, '')}
            >
              <Trash2 />
            </IconButton>
          )}
        </span>
      </div>
    )
  }
  async function downloadAndChoose({ kind, id }: ModelChoice) {
    askDownload(undefined)
    const version = resetVersion.current
    setWaiting((current) => ({ ...current, [kind]: id }))
    const installed = await call<boolean>({ op: 'install', id })
    setWaiting((current) => ({ ...current, [kind]: undefined }))
    if (!installed || version !== resetVersion.current) return
    // Keep edits made while downloading, including a change of speech language.
    invalidate()
    set((current) =>
      id === 'gigaam' && current.language === 'en' ? current : { ...current, [kind]: id },
    )
  }
  const installed = new Set(s.models.filter((model) => model.installed).map((model) => model.id))
  function modelPicker(kind: SpeechKind) {
    const title =
      kind === 'dictation' ? t('Диктовка', 'Dictation') : t('Встречи и заметки', 'Meetings and notes')
    const selected = draft[kind]
    const choice = { language: draft.language, uiLanguage: language }
    const options =
      kind === 'dictation' ? dictationChoices(choice) : ([...meetingChoices(choice), 'openai'] as const)
    const pending = waiting[kind]
    if (pending)
      return (
        <Row title={title} sub={modelNames[pending]}>
          <ModelDownloadProgress
            compact
            fraction={s.downloads[pending] ?? 0}
            label={modelNames[pending]}
            cancel={act({ op: 'cancelInstall', id: pending })}
          />
        </Row>
      )
    const missing = (id: string) => s.models.find((m) => m.id === id && id !== 'openai' && !m.installed)
    const incompatible = (id: string) => id === 'gigaam' && draft.language === 'en'
    function choose(value: string) {
      const id = options.find((option) => option === value)
      if (!id || incompatible(id)) return
      const info = missing(id)
      if (info) {
        if (s.downloads[id] != null) void downloadAndChoose({ kind, id })
        else askDownload({ kind, id, bytes: info.bytes })
      } else if (selected !== id) patch({ [kind]: id })
    }
    const description =
      selected === 'openai'
        ? t('Аудио отправляется в OpenAI', 'Audio is sent to OpenAI')
        : missing(selected)
          ? t('Выберите модель, чтобы скачать', 'Select a model to download it')
          : t('На устройстве', 'On device')
    return (
      <Row title={title} sub={description}>
        <Select
          aria-label={title}
          optionDetail={(id) => {
            const info = missing(id)
            const progress = info && s.downloads[info.id]
            return (
              <>
                {info && !incompatible(id) && (
                  <span className="model-option-download">
                    <Download size={13} aria-label={t('Скачать', 'Download')} />
                    {progress == null ? modelSize(info.bytes) : Math.floor(progress * 100) + '%'}
                  </span>
                )}
                {modelRating(id, choice)}
              </>
            )
          }}
          value={selected}
          onChange={(event) => choose(event.target.value)}
          onReselect={choose}
        >
          {options.map((id) => (
            <option value={id} key={id} disabled={incompatible(id)}>
              {modelNames[id]}
            </option>
          ))}
        </Select>
      </Row>
    )
  }
  function model(id: Model, description: string) {
    const info = s.models.find((x) => x.id === id),
      progress = s.downloads[id]
    const selected = draft.meeting === id || draft.dictation === id
    return (
      <div className="model-entry" key={id}>
        <Row
          title={modelNames[id]}
          sub={description + (info?.bytes ? ' · ' + modelSize(info.bytes) : '')}
        >
          <div className="model-tools">
            {info?.installed && progress == null && probeButton(id)}
            {progress != null ? (
              <ModelDownloadProgress
                compact
                fraction={progress}
                speed={s.downloadSpeeds?.[id]}
                label={modelNames[id]}
                cancel={act({ op: 'cancelInstall', id })}
              />
            ) : !info?.installed ? (
              <button
                className="secondary"
                aria-label={t('Скачать ', 'Download ') + modelNames[id]}
                onClick={act({ op: 'install', id })}
              >
                <Download />
                {t('Скачать', 'Download')}
              </button>
            ) : selected ? (
              <span className="good">
                <Check size={15} />
                {t('Выбрано', 'Selected')}
              </span>
            ) : null}
            {info?.installed && progress == null && (
              <IconButton
                label={t('Удалить с устройства ', 'Remove from device · ') + modelNames[id]}
                disabled={!!testing || !!s.active || !!s.queue.length}
                onClick={() => askRemoval(id)}
              >
                <Trash2 size={15} />
              </IconButton>
            )}
          </div>
        </Row>
        {report(id)}
      </div>
    )
  }
  function modelHint(provider: Provider) {
    return (
      <p className="model-id-hint">
        {t('В каталоге моделей ', 'In the ')}
        {providers[provider]}
        {t(
          ' скопируйте API ID чат-модели, например ',
          ' model catalog, copy a chat model’s API ID, e.g. ',
        )}
        <code>{defaults.models[provider]}</code>.
      </p>
    )
  }
  function voiceModel(id: 'silero' | 'sortformer', title: string, description: string) {
    const installed = !!s.models.find((item) => item.id === id)?.installed
    const progress = s.downloads[id]
    const checked = id === 'silero' ? draft.silence : draft.separate
    return (
      <div className="voice-model">
        <Row title={title} sub={description}>
          <div className="voice-model-controls">
            {progress != null ? (
              <ModelDownloadProgress
                compact
                fraction={progress}
                speed={s.downloadSpeeds?.[id]}
                label={modelNames[id]}
                cancel={act({ op: 'cancelInstall', id })}
              />
            ) : installed ? (
              probeButton(id)
            ) : (
              <button className="secondary" onClick={act({ op: 'install', id })}>
                <Download /> {t('Скачать', 'Download')}
              </button>
            )}
            <Toggle
              label={title}
              checked={installed && checked}
              disabled={!installed}
              onChange={(value) => patch(id === 'silero' ? { silence: value } : { separate: value })}
            />
            {installed && progress == null && (
              <IconButton
                label={t('Удалить с устройства ', 'Remove from device · ') + modelNames[id]}
                disabled={!!testing || !!s.active || !!s.queue.length}
                onClick={() => askRemoval(id)}
              >
                <Trash2 size={15} />
              </IconButton>
            )}
          </div>
        </Row>
        {report(id)}
      </div>
    )
  }

  return (
    <div className="settings">
      {download && (
        <Modal title={t('Скачать модель?', 'Download model?')} close={() => askDownload(undefined)}>
          <p>
            <strong>{modelNames[download.id]}</strong> · {modelSize(download.bytes)}
          </p>
          <p className="hint">
            {download.kind === 'dictation'
              ? t(
                  'После загрузки Resona выберет эту модель для диктовки.',
                  'Resona will select this model for dictation after it downloads.',
                )
              : t(
                  'После загрузки Resona выберет эту модель для встреч и заметок.',
                  'Resona will select this model for meetings and notes after it downloads.',
                )}
          </p>
          <div className="actions">
            <button className="secondary" onClick={() => askDownload(undefined)}>
              {t('Отменить', 'Cancel')}
            </button>
            <button className="primary" onClick={() => void downloadAndChoose(download)}>
              <Download size={15} aria-hidden />
              {t('Скачать', 'Download')}
            </button>
          </div>
        </Modal>
      )}
      {removing && (
        <Modal
          title={t('Переместить модель в корзину?', 'Move model to trash?')}
          close={() => askRemoval(undefined)}
        >
          <p className="hint">
            {modelNames[removing]} · {modelSize(s.models.find((m) => m.id === removing)!.bytes)}
            <br />
            {t(
              'Записи и тексты сохранятся. Модель можно скачать снова.',
              'Recordings and transcripts will stay here. You can download the model again.',
            )}
          </p>
          <div className="actions">
            <button className="secondary" onClick={() => askRemoval(undefined)}>
              {t('Отменить', 'Cancel')}
            </button>
            <button
              className="primary danger"
              onClick={async () => {
                const id = removing
                askRemoval(undefined)
                if (await call<boolean>({ op: 'removeModel', id })) {
                  invalidate()
                  toast(t('Модель перемещена в корзину', 'Model moved to trash'))
                }
              }}
            >
              {t('В корзину', 'Move to trash')}
            </button>
          </div>
        </Modal>
      )}
      <div ref={tabs} className="tabs">
        {(Object.keys(settingsTabs) as SettingsTab[]).map((t) => (
          <button key={t} aria-pressed={tab === t} onClick={() => select(t)}>
            {settingsTabs[t]}
          </button>
        ))}
      </div>
      <section key={tab} className="settings-scroll settings-layout" data-settings-tab={tab}>
        {tab === 'appearance' && (
          <Appearance prefs={s.prefs} change={(patch) => void call({ op: 'settings', prefs: patch })} />
        )}
        {tab === 'sections' && (
          <>
            <SectionOrder prefs={draft} patch={patch} />
            <div className="group">
              <Row title={t('Типы объектов', 'Object types')}>
                <button className="secondary" onClick={() => manageTypes(true)}>
                  {t('Настроить', 'Customize')}
                </button>
              </Row>
            </div>
            {managingTypes && <TopicTypes s={s} close={() => manageTypes(false)} />}
            <div className="sections-actions">
              <p className="hint">
                {t(
                  'Скрытые задачи и объекты остаются в библиотеке. ИИ пропустит их при анализе.',
                  'Hidden tasks and objects stay in your library. AI skips them during analysis.',
                )}
              </p>
              {(draft.showDictations ||
                draft.showCalendar ||
                draft.showTasks ||
                draft.showObjects ||
                draft.showVocabulary) && (
                <button
                  className="secondary"
                  onClick={() =>
                    patch({
                      showDictations: false,
                      showVocabulary: false,
                      showCalendar: false,
                      showTasks: false,
                      showObjects: false,
                    })
                  }
                >
                  {t('Оставить только записи', 'Show recordings only')}
                </button>
              )}
            </div>
          </>
        )}
        {tab === 'access' && (
          <>
            <Access s={s} onListen={(listen) => void call({ op: 'settings', prefs: { listen } })} />
            <h2>{t('Встречи', 'Meetings')}</h2>
            <div className="group">
              {(
                [
                  ['start', t('Начать запись', 'Start recording')],
                  ['pause', t('Пауза и продолжение', 'Pause or resume')],
                  ['stop', t('Завершить и сохранить', 'Stop and save')],
                ] as const
              ).map(([action, label]) => (
                <Row key={action} title={label}>
                  <Shortcut
                    label={label}
                    mac={s.mac}
                    value={draft.meetingKeys[action]}
                    change={(key) => patch({ meetingKeys: { ...draft.meetingKeys, [action]: key } })}
                  />
                </Row>
              ))}
            </div>
            <p className="hint">
              {t(
                'Сочетания работают и в других приложениях.',
                'These shortcuts also work in other apps.',
              )}
            </p>
            <StartupSettings
              mac={s.mac}
              prefs={s.prefs}
              startup={s.startup}
              patch={(prefs) => void call({ op: 'settings', prefs })}
              onOpenStartupSettings={act({ op: 'startupSettings' })}
            />
          </>
        )}
        {tab === 'voice' && (
          <>
            <h2>{t('Режимы записи', 'Recording modes')}</h2>
            <div className="group recording-mode-settings">
              <Row
                title={t('Голосовые заметки', 'Voice notes')}
                sub={t(
                  'Показывать на панели записи режим «Заметка». Он записывает только микрофон.',
                  'Show Note on the recording bar to record just the microphone.',
                )}
              >
                <Toggle
                  label={t('Голосовые заметки', 'Voice notes')}
                  checked={s.prefs.voiceNotesEnabled}
                  onChange={(voiceNotesEnabled) =>
                    void call({ op: 'settings', prefs: { voiceNotesEnabled } })
                  }
                />
              </Row>
            </div>
            <h2>{t('Ввод и язык', 'Input and language')}</h2>
            <div className="group">
              <Row
                title={t('Микрофон', 'Microphone')}
                sub={t('Для встреч, заметок и диктовки', 'For meetings, notes, and dictation')}
              >
                <Select
                  aria-label={t('Микрофон', 'Microphone')}
                  value={draft.micId}
                  onChange={(e) => patch({ micId: e.target.value })}
                >
                  <option value="">{t('Системный по умолчанию', 'System default')}</option>
                  {draft.micId && !devices.some((d) => d.id === draft.micId) && (
                    <option value={draft.micId} disabled>
                      {t('Устройство недоступно', 'Device unavailable')}
                    </option>
                  )}
                  {devices.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name}
                    </option>
                  ))}
                </Select>
              </Row>
              <Row title={t('Язык речи', 'Speech language')}>
                <Select
                  aria-label={t('Язык речи', 'Speech language')}
                  value={draft.language}
                  onChange={(e) =>
                    patch({
                      language: e.target.value as Preferences['language'],
                      ...(e.target.value === 'en' && draft.dictation === 'gigaam'
                        ? { dictation: 'parakeet' }
                        : {}),
                      ...(e.target.value === 'en' && draft.meeting === 'gigaam'
                        ? {
                            meeting:
                              meetingChoices({ ...draft, language: 'en' }).find(
                                (id) =>
                                  id !== 'gigaam' && s.models.some((m) => m.id === id && m.installed),
                              ) ?? 'whisperTurbo',
                          }
                        : {}),
                    })
                  }
                >
                  <option value="auto">{t('Автоопределение', 'Auto-detect')}</option>
                  <option value="ru">{t('Русский', 'Russian')}</option>
                  <option value="en">English</option>
                </Select>
              </Row>
            </div>
            <h2>{t('Паузы и тишина', 'Pauses and silence')}</h2>
            <div className="group">
              {voiceModel(
                'silero',
                t('Пропускать тишину', 'Skip silence'),
                t('Silero VAD разделяет речь по паузам.', 'Silero VAD splits speech at pauses.'),
              )}
              <Row
                title={t('Напоминание о тишине', 'Silence reminder')}
                sub={t(
                  'Во время встречи, если на обеих дорожках тихо.',
                  'During a meeting, when both tracks are quiet.',
                )}
              >
                <Select
                  aria-label={t('Напоминание о тишине', 'Silence reminder')}
                  value={draft.quietMinutes}
                  onChange={(e) => patch({ quietMinutes: +e.target.value })}
                >
                  <option value={0}>{t('Выключено', 'Off')}</option>
                  {[2, 5, 10, 15].map((minutes) => (
                    <option key={minutes} value={minutes}>
                      {t(`Через ${minutes} мин`, `After ${minutes} min`)}
                    </option>
                  ))}
                </Select>
              </Row>
            </div>
            <h2>{t('Модели речи', 'Speech models')}</h2>
            <div className="group voice-pickers">
              {modelPicker('dictation')}
              {modelPicker('meeting')}
              <Row
                title={t('Авторасшифровка', 'Automatic transcription')}
                sub={t(
                  'После записи или импорта. Вручную можно запустить из карточки.',
                  'After recording or import. You can also start it from the recording.',
                )}
              >
                <Toggle
                  label={t('Авторасшифровка', 'Automatic transcription')}
                  checked={draft.autoTranscribe}
                  onChange={(autoTranscribe) => patch({ autoTranscribe })}
                />
              </Row>
              {draft.meeting === 'openai' && (
                <>
                  <Row title={t('Модель OpenAI', 'OpenAI model')}>
                    <Select
                      aria-label={t('Модель OpenAI', 'OpenAI model')}
                      value={draft.cloudModel}
                      onChange={(e) =>
                        patch({ cloudModel: e.target.value as Preferences['cloudModel'] })
                      }
                    >
                      <option value="whisper-1">whisper-1</option>
                      <option value="gpt-transcribe">gpt-transcribe</option>
                    </Select>
                  </Row>
                  {secret('openai', t('Ключ OpenAI', 'OpenAI API key'), probeButton('openai'))}
                  {report('openai')}
                </>
              )}
            </div>
            <h2>{t('Локальные модели', 'Local models')}</h2>
            <div className="group local-models">
              {localModels()
                .sort(([a], [b]) => Number(installed.has(b)) - Number(installed.has(a)))
                .map(([id, description]) => model(id, description))}
            </div>
            <h2>{t('Голоса участников', 'Speaker separation')}</h2>
            <div className="group">
              {voiceModel(
                'sortformer',
                t('Разделять реплики', 'Detect speaker changes'),
                t(
                  'Sortformer отмечает смену голоса в системном звуке и файлах без нумерации участников.',
                  'Sortformer detects voice changes in system audio and files without numbering speakers.',
                ),
              )}
            </div>
          </>
        )}
        {tab === 'ai' && (
          <>
            <h2>{t('Модель анализа', 'Analysis model')}</h2>
            {s.libraryProtection === 'plain' && (
              <p className="hint">
                {t(
                  'API-ключи сохраняются без шифрования. Включить шифрование библиотеки можно в разделе «Данные».',
                  'API keys are saved unencrypted. You can enable library encryption under Data.',
                )}
              </p>
            )}
            <div className="group ai-connection">
              <div className="ai-pair">
                <div className="field">
                  {t('Провайдер анализа', 'Analysis provider')}
                  <Select
                    aria-label={t('Провайдер анализа', 'Analysis provider')}
                    value={draft.provider}
                    onChange={(e) => patch({ provider: e.target.value as Provider })}
                  >
                    {Object.entries(providers).map(([v, n]) => (
                      <option value={v} key={v}>
                        {n}
                      </option>
                    ))}
                  </Select>
                </div>
                <label className="field">
                  {t('Модель анализа · API ID', 'Analysis model · API ID')}
                  <input
                    aria-label={t('Модель анализа · API ID', 'Analysis model · API ID')}
                    maxLength={200}
                    spellCheck={false}
                    value={draft.models[draft.provider]}
                    onChange={(e) =>
                      patch({ models: { ...draft.models, [draft.provider]: e.target.value } })
                    }
                  />
                </label>
                <Reasoning
                  context={t('Анализ', 'Analysis')}
                  provider={draft.provider}
                  model={draft.models[draft.provider]}
                  value={draft.effort[draft.provider]}
                  onChange={(value) => patch({ effort: { ...draft.effort, [draft.provider]: value } })}
                />
              </div>
              {modelHint(draft.provider)}
              <div className="ai-auth">
                {secret(
                  draft.provider,
                  t('Ключ ', 'API key for ') + providers[draft.provider],
                  probeButton('provider'),
                )}
              </div>
              {report('provider')}
            </div>
            <h2>{t('Ассистент в библиотеке', 'Library assistant')}</h2>
            <div className="group ai-connection">
              <Row
                title={t('Чат рядом с поиском', 'Chat alongside search')}
                sub={t(
                  'Провайдер получит вопрос, недавнюю переписку и до восьми фрагментов записей и диктовок.',
                  'Your provider receives the question, recent messages and up to eight recording or dictation excerpts.',
                )}
              >
                <Toggle
                  label={t('Чат рядом с поиском', 'Chat alongside search')}
                  checked={draft.assistantEnabled}
                  onChange={(assistantEnabled) => patch({ assistantEnabled })}
                />
              </Row>
              {draft.assistantEnabled && (
                <>
                  <div className="ai-pair">
                    <div className="field">
                      {t('Провайдер чата', 'Chat provider')}
                      <Select
                        aria-label={t('Провайдер чата', 'Chat provider')}
                        value={draft.assistantProvider}
                        onChange={(e) => {
                          const assistantProvider = e.target.value as Provider
                          const next = mergeProviderPreferences(draft, { assistantProvider })
                          patch({
                            assistantProvider,
                            assistantModel: next.assistantModel,
                            assistantModels: next.assistantModels,
                          })
                        }}
                      >
                        {Object.entries(providers).map(([v, n]) => (
                          <option key={v} value={v}>
                            {n}
                          </option>
                        ))}
                      </Select>
                    </div>
                    <label className="field">
                      {t('Модель чата · API ID', 'Chat model · API ID')}
                      <input
                        aria-label={t('Модель чата · API ID', 'Chat model · API ID')}
                        maxLength={200}
                        spellCheck={false}
                        value={draft.assistantModel}
                        onChange={(e) =>
                          patch({
                            assistantModel: e.target.value,
                            assistantModels: {
                              ...draft.assistantModels,
                              [draft.assistantProvider]: e.target.value,
                            },
                          })
                        }
                      />
                    </label>
                    <Reasoning
                      context={t('Ассистент', 'Assistant')}
                      provider={draft.assistantProvider}
                      model={draft.assistantModel}
                      value={draft.assistantEffort[draft.assistantProvider]}
                      onChange={(value) =>
                        patch({
                          assistantEffort: {
                            ...draft.assistantEffort,
                            [draft.assistantProvider]: value,
                          },
                        })
                      }
                    />
                  </div>
                  {modelHint(draft.assistantProvider)}
                  {draft.assistantProvider !== draft.provider ? (
                    <div className="ai-auth">
                      {secret(
                        draft.assistantProvider,
                        t('Ключ ', 'API key for ') + providers[draft.assistantProvider],
                        probeButton('assistant'),
                      )}
                    </div>
                  ) : (
                    <div className="ai-auth">
                      <p className="hint">
                        {t(
                          'Один ключ провайдера используется для анализа и чата. Модели выбираются отдельно.',
                          'Analysis and chat share the provider key. Their models are selected separately.',
                        )}
                      </p>
                      {probeButton('assistant')}
                    </div>
                  )}
                  {report('assistant')}
                </>
              )}
            </div>
            <DictationCleanupSettings
              probe={probeButton('cleanup')}
              report={report('cleanup')}
              draft={draft}
              patch={patch}
              secret={secret}
            />
            <h2>{t('Анализ записей', 'Recording analysis')}</h2>
            <div className="group">
              <Row
                title={t('Автоматический анализ', 'Automatic analysis')}
                sub={t(
                  'Отправлять провайдеру расшифровки новых встреч и заметок.',
                  'Send new meeting and note transcripts to your provider.',
                )}
              >
                <Toggle
                  label={t('Автоматический анализ', 'Automatic analysis')}
                  checked={draft.autoIndex}
                  onChange={(autoIndex) => patch({ autoIndex })}
                />
              </Row>
              <Row
                title={t('Задачи и объекты', 'Tasks and objects')}
                sub={t(
                  'Только из включённых разделов. В чате всегда нужно подтверждение.',
                  'Only enabled sections. Chat always asks before creating items.',
                )}
              >
                <Select
                  aria-label={t('Задачи и объекты', 'Tasks and objects')}
                  value={draft.objectMode}
                  onChange={(e) => patch({ objectMode: e.target.value as Preferences['objectMode'] })}
                >
                  <option value="off">{t('Не извлекать', 'Off')}</option>
                  <option value="review">{t('С подтверждением', 'Review first')}</option>
                  <option value="automatic">{t('Автоматически', 'Automatic')}</option>
                </Select>
              </Row>
            </div>
            <div className="group">
              <PromptField
                label={t('Базовый промпт анализа', 'Base analysis prompt')}
                hint={t(
                  'Пожелания из заметок и устные просьбы дополняют анализ встречи. Формат ответа и выбранные разделы сохраняются.',
                  'Notes and spoken requests add to the meeting analysis. The response format and enabled sections still apply.',
                )}
                standard={defaultAnalysisPrompt}
                value={draft.analysisPrompt}
                change={(analysisPrompt) => patch({ analysisPrompt })}
              />
            </div>
            <h2>{t('Выжимка с ИИ', 'AI summary')}</h2>
            <div className="group">
              <PromptField
                label={t('Промпт выжимки', 'Summary prompt')}
                hint={t(
                  'Задаёт текст выжимки записи и выжимок с ИИ в календаре. Не меняет извлечение задач и объектов.',
                  'Controls recording summaries and AI summaries in Calendar. Does not change task and object extraction.',
                )}
                standard={defaultPrompt}
                value={prompt === defaultPrompt ? '' : prompt}
                change={(value) => patch({ summaryPrompt: value || defaultPrompt })}
              />
            </div>
            <SummarySettings prefs={draft} patch={patch} />
            <h2>{t('Локальные агенты', 'Local agents')}</h2>
            <div className="group">
              <Row
                title={t('Доступ через CLI', 'CLI access')}
                sub={t(
                  'Программы вашей учётной записи смогут читать текст видимых разделов, без аудио и ключей.',
                  'Programs under your account can read text from visible sections. Audio and keys stay private.',
                )}
              >
                <Toggle
                  label={t('Доступ через CLI', 'CLI access')}
                  checked={draft.cliEnabled}
                  onChange={(cliEnabled) => patch({ cliEnabled })}
                />
              </Row>
            </div>
          </>
        )}
        {tab === 'storage' && (
          <>
            <LibraryFolder s={s} />
            <DataSettings key={s.prefs.repo + String(s.keys.token)} s={s} />
            <DataRemoval s={s} testing={!!testing} />
          </>
        )}
      </section>
      {changed && (
        <div className="actions save">
          <button
            onClick={() => {
              resetVersion.current++
              invalidate()
              change({})
              set(s.prefs)
            }}
          >
            {t('Отменить', 'Cancel')}
          </button>
          <button className="primary" disabled={saving} onClick={() => save()}>
            {t('Сохранить', 'Save')}
          </button>
        </div>
      )}
    </div>
  )
}
