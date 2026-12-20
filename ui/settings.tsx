import { dictationChoices, modelRating, meetingChoices } from './model-accuracy'
import { StartupSettings } from './startup-settings'
import { VoiceFeatures } from './voice-features'
import {
  ModelInstallButton,
  ModelRemovalDialog,
  ModelRemoveButton,
  type ModelRemoval,
} from './model-actions'
import { LibraryFolder, DataRemoval, TestWorkspace } from './library-settings'
import { DictationCleanupSettings } from './dictation-cleanup-settings'
import { SummarySettings, Reasoning } from './summary-settings'
import { RecipeSettings } from './recipe-settings'
import { DictationInsertionSettings } from './dictation-insertion-settings'
import { Spinner } from './spinner'
import { DataSettings } from './sync-setup'
import { AccessGuide, type AccessKind } from './access-guide'
import { keyPrivacyLabel } from '../desktop/key-access'
import './access-permissions.css'
import { Appearance } from './appearance'
import { PromptField } from './prompt-field'
import { TopicTypes } from './topic-types'
import { TopicSymbol } from './topic-symbol'
import { analysisTypes, customTypeNames, topicTypeKey } from '../desktop/objects'
import { remapAnalysisTypes } from '../desktop/topic-types'
import { speechDefaultsForLanguage } from '../speech/types'
import { refreshSettings, settingsChanges } from './settings-draft'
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
import { DictationBindings, DictationRows, Shortcut } from './shortcut'
import { Select, usePanel } from './controls'
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  Check,
  ChevronDown,
  X,
  Mic,
  Volume2,
  VolumeX,
  Keyboard,
  Download,
  RefreshCw,
  Trash2,
  CircleAlert,
  AudioLines,
  Link2,
} from 'lucide-react'
import { defaults, objectLabels } from '../desktop/domain'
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
  get features() {
    return t('Функции', 'Features')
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
export type SettingsTab = keyof typeof settingsTabs | 'testing'
type SpeechKind = 'dictation' | 'meeting'
type ModelChoice = { kind: SpeechKind; id: Preferences[SpeechKind] }
function localModels(installed: ReadonlySet<Model>, showLegacy: boolean) {
  const choices: [Model, string][] = [
    [
      'gigaam4',
      t(
        'Встречи и диктовка на русском и английском · Q8',
        'Meetings and dictation in Russian and English · Q8',
      ),
    ],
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
  if (showLegacy) choices.push(['gigaam', t('Предыдущая версия', 'Legacy version')])
  return choices.sort(([a], [b]) => Number(installed.has(b)) - Number(installed.has(a)))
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
function AnalysisTypes({
  s,
  draft,
  patch,
  sections,
}: {
  s: Snapshot
  draft: Preferences
  patch: (p: Partial<Preferences>) => void
  sections: () => void
}) {
  const [open, setOpen] = useState(false)
  const { group, trigger, panel } = usePanel(open, () => setOpen(false))
  const excluded = draft.excludedAnalysisTypes
  const customTypes = useMemo(
    () => customTypeNames(s.entries, s.prefs.topicStyles),
    [s.entries, s.prefs.topicStyles],
  )
  const choices = [
    ...analysisTypes.map((key) => ({ key, label: objectLabels[key] })),
    ...customTypes.map((label) => ({
      key: topicTypeKey({ type: 'custom', customType: label }),
      label,
    })),
  ]
  const visible = (key: string) => (key === 'task' ? draft.showTasks : draft.showObjects)
  const selected = choices.filter(({ key }) => visible(key) && !excluded.includes(key))
  const any = selected.length > 0
  const caption = !any
    ? t('Ничего не выбрано', 'None selected')
    : selected.length === choices.length
      ? t('Все типы', 'All types')
      : selected.length === 1
        ? selected[0].label
        : t(
            `Выбрано ${selected.length} из ${choices.length}`,
            `${selected.length} of ${choices.length} selected`,
          )
  const hidden = !draft.showObjects || !draft.showTasks
  const title = t('Что извлекать', 'What to extract')
  return (
    <div className="analysis-extraction" role="group" aria-label={title}>
      <Row
        title={title}
        sub={
          hidden
            ? t(
                'Чтобы выбрать недоступные типы, включите их разделы.',
                'Enable hidden sections to select their types.',
              )
            : any
              ? t(
                  'Выбор действует со следующего анализа. Сохранённые объекты останутся в библиотеке.',
                  'Applies to future analyses. Saved objects stay in your library.',
                )
              : t(
                  'Без выбранных типов останется только выжимка.',
                  'With no types selected, you’ll get just the summary.',
                )
        }
      >
        <div className="rs-control rs-select analysis-types-select" ref={group}>
          <button
            type="button"
            className="rs-trigger"
            ref={trigger}
            aria-label={title}
            aria-haspopup="dialog"
            aria-expanded={open}
            onClick={() => setOpen(!open)}
            onKeyDown={(event) => {
              if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
                event.preventDefault()
                const last = event.key === 'ArrowUp'
                setOpen(true)
                requestAnimationFrame(() => {
                  const inputs = panel.current?.querySelectorAll<HTMLInputElement>('input:enabled')
                  inputs?.[last ? inputs.length - 1 : 0]?.focus({ preventScroll: true })
                })
              }
            }}
          >
            <span>{caption}</span>
            <ChevronDown size={14} aria-hidden />
          </button>
          {open && (
            <div
              ref={panel}
              popover="manual"
              role="dialog"
              aria-label={title}
              className="rs-popover analysis-types-popover"
              onKeyDown={(event) => {
                if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return
                event.preventDefault()
                const inputs = Array.from(
                  panel.current?.querySelectorAll<HTMLInputElement>('input:enabled') ?? [],
                )
                if (!inputs.length) return
                const index = inputs.indexOf(document.activeElement as HTMLInputElement)
                const target =
                  event.key === 'Home'
                    ? 0
                    : event.key === 'End'
                      ? inputs.length - 1
                      : (index + (event.key === 'ArrowDown' ? 1 : -1) + inputs.length) % inputs.length
                inputs[target]?.focus()
              }}
            >
              {choices.map(({ key, label }) => (
                <label
                  className="analysis-type-option"
                  key={key}
                  data-hidden={!visible(key)}
                  title={s.prefs.topicStyles.find((style) => style.key === key)?.description}
                >
                  <input
                    type="checkbox"
                    disabled={!visible(key)}
                    checked={visible(key) && !excluded.includes(key)}
                    onChange={(event) =>
                      patch({
                        excludedAnalysisTypes: event.target.checked
                          ? excluded.filter((type) => type !== key)
                          : [...excluded, key],
                      })
                    }
                  />
                  <span className="analysis-type-check" aria-hidden="true">
                    <Check size={13} strokeWidth={3} />
                  </span>
                  <TopicSymbol typeKey={key} styles={s.prefs.topicStyles} />
                  <span>{label}</span>
                </label>
              ))}
              {hidden && (
                <button type="button" className="analysis-types-sections" onClick={sections}>
                  {t('Настроить функции', 'Manage features')}
                </button>
              )}
            </div>
          )}
        </div>
      </Row>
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
  children,
}: {
  children?: ReactNode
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
  const bindings = {
    hotkey: s.prefs.hotkey,
    handsFreeHotkey: s.prefs.handsFreeHotkey,
    mac: s.mac,
    native: s.permissions.keys,
    disabled: pending,
    change: (mode: 'hold' | 'handsFree', value: string) =>
      void call({ op: 'dictationShortcut', mode, value }),
  }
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
        !s.permissions.shortcutsReserved &&
        s.prefs.listen !== false &&
        !s.permissions.hook &&
        s.permissions.issue !== 'failed'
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
  }, [
    s.mac,
    s.permissions.shortcutsReserved,
    s.outsideApplications,
    pending,
    s.prefs.listen,
    s.permissions.hook,
    s.permissions.issue,
  ])
  async function allow(what: AccessKind) {
    setRequesting(true)
    try {
      await call({ op: 'access', what })
      if (s.mac) setAttempted(what)
    } finally {
      setRequesting(false)
    }
  }
  const help = (
    <button
      type="button"
      className="secondary guide-launch"
      disabled={pending}
      onClick={() => showGuide('help')}
    >
      {t('Настроить по шагам', 'Step-by-step setup')}
    </button>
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
        ? !s.permissions.shortcutsReserved && s.prefs.listen !== false && !s.permissions.hook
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
              'Микрофон нужен для вашего голоса, системный звук для собеседников. Можно настроить их по очереди.',
              'The microphone captures your voice. System audio captures other people. Set them up one at a time.',
            )}
          </p>
          {help}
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
          if (s.permissions.shortcutsReserved && id === 'keys')
            return (
              <div key={id} className="permission-item">
                <div className="permission row">
                  <span className="icon-chip" aria-hidden>
                    <Icon size={20} />
                  </span>
                  <span>
                    <strong>{t('Горячие клавиши', 'Keyboard shortcuts')}</strong>
                    <small>
                      {t(
                        'Сейчас сочетания клавиш работают в основной Resona. Когда вы выйдете из неё, они переключатся на Resona Test.',
                        'The regular Resona app is using the shortcuts. Quit it to use them in Resona Test.',
                      )}
                    </small>
                  </span>
                </div>
              </div>
            )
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
      {!s.permissions.shortcutsReserved && onListen && (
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
      {!s.permissions.shortcutsReserved &&
        !locked &&
        (s.prefs.listen !== false || children) &&
        (onListen ? (
          <>
            <h2>{t('Горячие клавиши', 'Keyboard shortcuts')}</h2>
            <p className="hint">
              {t(
                'Сочетания работают и в других приложениях.',
                'These shortcuts also work in other apps.',
              )}
            </p>
            <div className="group recording-bindings">
              {s.prefs.listen !== false && <DictationRows {...bindings} />}
              {children}
            </div>
          </>
        ) : (
          <DictationBindings {...bindings} />
        ))}
      {!s.permissions.shortcutsReserved && !locked && s.mac && s.prefs.listen !== false && (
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
          initial={
            first
              ? { goal: 'access', step: guide === 'help' ? 'mic' : guide }
              : guide === 'help'
                ? undefined
                : { goal: guide === 'system' ? 'meeting' : 'dictation', step: guide }
          }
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
  const [removing, askRemoval] = useState<ModelRemoval>()
  const [download, askDownload] = useState<ModelChoice & { bytes: number }>()
  const [waiting, setWaiting] = useState<Partial<Pick<Preferences, SpeechKind>>>({})
  const resetVersion = useRef(0)
  const lastPrefs = useRef(s.prefs)
  useEffect(() => {
    const previous = lastPrefs.current
    lastPrefs.current = s.prefs
    set((draft) => refreshSettings(previous, draft, s.prefs))
  }, [s.prefs])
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
  const changes = settingsChanges(editable(s.prefs), editable(draft))
  const changed = Object.keys(keys).length > 0 || Object.keys(changes).length > 0
  async function save() {
    setSaving(true)
    const success = await call<boolean>({ op: 'settings', prefs: changes, keys })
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
                : t('Вставьте сюда ключ', 'Paste your API key here')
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
    set((current) => ({ ...current, [kind]: id, [kind + 'Chosen']: true }))
  }
  const installed = new Set(s.models.filter((model) => model.installed).map((model) => model.id))
  const showLegacy = s.models.some((m) => m.id === 'gigaam' && (m.installed || m.detached))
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
    function choose(value: string) {
      const id = options.find((option) => option === value)
      if (!id) return
      const info = missing(id)
      if (info) {
        if (info.detached || s.downloads[id] != null) void downloadAndChoose({ kind, id })
        else askDownload({ kind, id, bytes: info.bytes })
      } else patch({ [kind]: id, [kind + 'Chosen']: true })
    }
    const description =
      selected === 'openai'
        ? t('Аудио отправляется в OpenAI', 'Audio is sent to OpenAI')
        : selected === 'gigaam' && installed.has(selected)
          ? t('Сейчас используется GigaAM v3', 'Currently using GigaAM v3')
          : missing(selected)?.detached
            ? t('Выберите модель, чтобы подключить', 'Select a model to reconnect it')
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
                {info?.detached ? (
                  <span className="model-option-download">
                    <Link2 size={13} /> {t('Из Resona', 'From Resona')}
                  </span>
                ) : (
                  info && (
                    <span className="model-option-download">
                      <Download size={13} aria-label={t('Скачать', 'Download')} />
                      {progress == null ? modelSize(info.bytes) : Math.floor(progress * 100) + '%'}
                    </span>
                  )
                )}
                {modelRating(id, choice)}
              </>
            )
          }}
          value={selected === 'gigaam' ? '' : selected}
          onChange={(event) => choose(event.target.value)}
          onReselect={choose}
        >
          {selected === 'gigaam' && (
            <option value="" disabled>
              {t('Выберите модель', 'Choose a model')}
            </option>
          )}
          {options.map((id) => (
            <option value={id} key={id}>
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
          sub={
            description +
            (info?.bytes ? ' · ' + modelSize(info.bytes) : '') +
            (info?.borrowed || info?.detached ? t(' · Из Resona', ' · From Resona') : '')
          }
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
              <ModelInstallButton id={id} detached={info?.detached} />
            ) : selected ? (
              <span className="good">
                <Check size={15} />
                {t('Выбрано', 'Selected')}
              </span>
            ) : null}
            {info?.installed && progress == null && (
              <ModelRemoveButton
                info={info}
                disabled={!!testing || !!s.active || !!s.queue.length}
                remove={askRemoval}
              />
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
        <ModelRemovalDialog
          model={removing}
          close={() => askRemoval(undefined)}
          onRemoved={invalidate}
        />
      )}
      <div ref={tabs} className="tabs">
        {(Object.keys(settingsTabs) as (keyof typeof settingsTabs)[]).map((t) => (
          <button key={t} aria-pressed={tab === t} onClick={() => select(t)}>
            {settingsTabs[t]}
          </button>
        ))}
        {__RESONA_TEST_TOOLS__ && s.testBuild && (
          <button aria-pressed={tab === 'testing'} onClick={() => select('testing')}>
            {t('Тестирование', 'Testing')}
          </button>
        )}
      </div>
      <section key={tab} className="settings-scroll settings-layout" data-settings-tab={tab}>
        {tab === 'appearance' && (
          <Appearance prefs={s.prefs} change={(patch) => void call({ op: 'settings', prefs: patch })} />
        )}
        {__RESONA_TEST_TOOLS__ && s.testBuild && tab === 'testing' && (
          <TestWorkspace s={s} dirty={changed || saving || !!testing} />
        )}
        {tab === 'features' && (
          <>
            <h2>{t('Режимы записи', 'Recording modes')}</h2>
            <div className="group">
              {(
                [
                  [
                    'meetingsEnabled',
                    t('Запись встреч', 'Record meetings'),
                    t('Микрофон и звук приложений.', 'Microphone and app audio.'),
                  ],
                  [
                    'voiceNotesEnabled',
                    t('Голосовые заметки', 'Voice notes'),
                    t('Запись только с микрофона.', 'Record from the microphone.'),
                  ],
                ] as const
              ).map(([key, title, sub]) => (
                <Row key={key} title={title} sub={sub}>
                  <Toggle
                    label={title}
                    checked={draft[key]}
                    onChange={(value) => patch({ [key]: value })}
                  />
                </Row>
              ))}
            </div>
            <SectionOrder prefs={draft} patch={patch} />
            {s.prefs.showObjects && (
              <div className="group sections-types">
                <Row title={t('Типы объектов', 'Object types')}>
                  <button className="secondary" onClick={() => manageTypes(true)}>
                    {t('Настроить', 'Customize')}
                  </button>
                </Row>
              </div>
            )}
            {s.prefs.showObjects && managingTypes && (
              <TopicTypes
                s={s}
                close={() => manageTypes(false)}
                changed={(_from, _to, change) =>
                  patch({
                    excludedAnalysisTypes: remapAnalysisTypes(draft.excludedAnalysisTypes, change),
                  })
                }
              />
            )}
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
            <Access s={s} onListen={(listen) => void call({ op: 'settings', prefs: { listen } })}>
              {s.prefs.meetingsEnabled && (
                <>
                  {(
                    [
                      ['start', t('Начать запись встречи', 'Start meeting recording')],
                      ['pause', t('Пауза и продолжение встречи', 'Pause or resume meeting')],
                      ['stop', t('Завершить и сохранить встречу', 'Stop and save meeting')],
                    ] as const
                  ).map(([action, label]) => (
                    <Row key={action} title={label}>
                      <Shortcut
                        label={label}
                        mac={s.mac}
                        value={draft.meetingKeys[action]}
                        change={(key) =>
                          patch({ meetingKeys: { ...draft.meetingKeys, [action]: key } })
                        }
                      />
                    </Row>
                  ))}
                </>
              )}
            </Access>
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
                      ...speechDefaultsForLanguage(
                        { ...draft, language: e.target.value as Preferences['language'] },
                        installed,
                      ),
                      ...(e.target.value === 'en' && draft.dictation === 'gigaam'
                        ? { dictation: 'parakeet' }
                        : {}),
                      ...(e.target.value === 'en' && draft.meeting === 'gigaam'
                        ? {
                            meeting:
                              meetingChoices({ ...draft, language: 'en' }).find((id) =>
                                s.models.some((m) => m.id === id && m.installed),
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
            <h2>{t('Модели речи', 'Speech models')}</h2>
            <div className="group voice-pickers">
              {modelPicker('dictation')}
              <DictationInsertionSettings
                value={draft.dictationInsertion}
                onChange={(dictationInsertion) => patch({ dictationInsertion })}
              />
              {modelPicker('meeting')}
              {draft.meeting === 'openai' && (
                <div className="speech-cloud-connection">
                  <div className="speech-cloud-fields">
                    {secret('openai', t('Ключ OpenAI', 'OpenAI API key'), null)}
                    <div className="field">
                      {t('Модель OpenAI', 'OpenAI model')}
                      <Select
                        aria-label={t('Модель OpenAI', 'OpenAI model')}
                        value={draft.cloudModel}
                        onChange={(e) => {
                          const cloudModel = e.target.value
                          if (cloudModel === 'whisper-1' || cloudModel === 'gpt-transcribe')
                            patch({ cloudModel })
                        }}
                      >
                        <option value="whisper-1">whisper-1</option>
                        <option value="gpt-transcribe">gpt-transcribe</option>
                      </Select>
                    </div>
                    {probeButton('openai')}
                  </div>
                  {report('openai')}
                </div>
              )}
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
            </div>
            <h2>{t('Локальные модели', 'Local models')}</h2>
            <div className="group local-models">
              {localModels(installed, showLegacy).map(([id, description]) => model(id, description))}
            </div>
            <VoiceFeatures
              snapshot={s}
              draft={draft}
              patch={patch}
              probe={probeButton}
              report={report}
              remove={askRemoval}
              testing={!!testing}
            />
          </>
        )}
        {tab === 'ai' && (
          <>
            <h2>{t('Модель анализа', 'Analysis model')}</h2>
            {s.libraryProtection === 'plain' && !s.previewLibrary && (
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
                  'Провайдер получит вопрос, недавнюю переписку и текст выбранных и связанных записей и объектов. Диктовки исключены.',
                  'Your provider receives the question, recent messages and text from selected and linked recordings and objects. Dictations are excluded.',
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
              {draft.objectMode !== 'off' && (
                <AnalysisTypes s={s} draft={draft} patch={patch} sections={() => select('features')} />
              )}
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
            <RecipeSettings prefs={draft} patch={patch} entries={s.entries} />
            {[
              ...new Set(
                Object.values(draft.schedules)
                  .filter((schedule) => schedule.enabled)
                  .map((schedule) => schedule.provider),
              ),
            ]
              .filter(
                (provider) =>
                  provider !== draft.provider &&
                  (!draft.assistantEnabled || provider !== draft.assistantProvider) &&
                  (!draft.dictationCleanup || provider !== draft.cleanupProvider) &&
                  !s.keys[provider],
              )
              .map((provider) => (
                <div className="group ai-connection" key={provider}>
                  {secret(
                    provider,
                    t('Ключ для выжимок · ', 'Summary API key · ') + providers[provider],
                    null,
                  )}
                </div>
              ))}
            {!s.previewLibrary && (
              <>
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
          </>
        )}
        {tab === 'storage' && (
          <>
            <LibraryFolder s={s} />
            {!s.previewLibrary && (
              <>
                <DataSettings key={s.prefs.repo + String(s.keys.token)} s={s} />
                {!(s.testBuild && s.originalLibrary) && <DataRemoval s={s} testing={!!testing} />}
              </>
            )}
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
