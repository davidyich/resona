import { useEffect, useState, type ReactNode } from 'react'
import {
  ArrowUpRight,
  X,
  ArrowLeft,
  Check,
  ChevronRight,
  Keyboard,
  Mic,
  RefreshCw,
  RotateCcw,
  AudioLines,
} from 'lucide-react'
import type { AccessState, Snapshot } from '../desktop/domain'
import { keyPrivacyLabel } from '../desktop/key-access'
import { t, translateMessage } from '../desktop/i18n'
import { call, IconButton, Modal } from './common'
import { Select } from './controls'
import { DictationBindings, shortcutLabel } from './shortcut'
import { Spinner } from './spinner'
import { ModelStep, TrialStep } from './dictation-setup'
import {
  type GuideAction,
  guideSteps,
  hasAudioAccess,
  rememberGuide,
  type AccessKind,
  type GuideGoal,
  type GuideLocation,
  type GuideStep,
} from './setup-guide'
import './access-guide.css'

export type { AccessKind } from './setup-guide'
type GuideState = AccessState | Snapshot

export function GuideChoices({ dictation, meeting }: { dictation: () => void; meeting: () => void }) {
  return (
    <div className="guide-choices">
      <button type="button" onClick={dictation}>
        <Mic size={20} />
        <span>
          <strong>{t('Диктовка', 'Dictation')}</strong>
          <small>
            {t(
              'Говорите, и текст появится там, где стоит курсор.',
              'Speak to type wherever your cursor is.',
            )}
          </small>
        </span>
        <ChevronRight size={16} />
      </button>
      <button type="button" onClick={meeting}>
        <AudioLines size={20} />
        <span>
          <strong>{t('Звук встреч', 'Meeting audio')}</strong>
          <small>
            {t(
              'Проверьте микрофон и звук собеседников.',
              'Check your microphone and the audio from other people.',
            )}
          </small>
        </span>
        <ChevronRight size={16} />
      </button>
    </div>
  )
}

function Next({
  onClick,
  disabled,
  children,
}: {
  onClick: () => void
  disabled: boolean
  children?: ReactNode
}) {
  return (
    <button type="button" className="primary" disabled={disabled} onClick={onClick}>
      {children ?? t('Дальше', 'Next')}
    </button>
  )
}

type StepProps = { s: GuideState; busy: boolean; run: GuideAction; next: () => void; last: boolean }
function PermissionStep({
  s,
  source,
  goal,
  recover,
  busy,
  run,
  next,
  last,
  permissionOnly,
  skipMicTest,
}: StepProps & {
  source: AccessKind
  goal: GuideGoal
  recover: boolean
  permissionOnly: boolean
  skipMicTest: () => void
}) {
  const [devices, setDevices] = useState<{ id: string; name: string }[]>([])
  const [tested, setTested] = useState(false)
  const target = source === 'keys' ? s.permissions.issue : source
  const [prompted, request] = useState<typeof target>()
  const [repairTarget, setRepair] = useState(recover ? target : undefined)
  const requested = !!target && prompted === target
  const repair = !!target && repairTarget === target
  const [checking, setChecking] = useState(false)
  const [trouble, setTrouble] = useState(recover)
  const keys = source === 'keys'
  const mic = source === 'mic'
  const keyIssue = s.permissions.issue
  const listen = s.prefs.listen !== false
  const input = keyIssue === 'input'
  const app = s.testBuild ? 'Resona Test' : 'Resona'
  const privacy = t('Конфиденциальность и безопасность', 'Privacy & Security')
  const section = mic
    ? t('Микрофон', 'Microphone')
    : keys
      ? input
        ? t('Мониторинг ввода', 'Input Monitoring')
        : keyPrivacyLabel(s.permissions.keyPane)
      : t('Запись экрана и системного звука', 'Screen & System Audio Recording')
  const allowed = keys ? s.permissions.keys : hasAudioAccess(s, source)
  const ready = keys ? listen && s.permissions.hook : permissionOnly ? allowed : s.signal[source]
  const silent = !keys && !permissionOnly && s.verified[source] && !ready
  const missing = !keys && tested && !s.verified[source]
  const retryKeys = keys && (allowed || keyIssue === 'failed' || !s.mac)
  const needMac = s.mac && !allowed && !retryKeys && (!keys || listen)
  const canRepair =
    needMac && !s.outsideApplications && (keys ? !!keyIssue : s.permissions[source] === 'denied')
  const askMic = mic && s.permissions.mic === 'not-determined'
  const openDirectly = requested || (mic && !askMic)
  const permissionLabel = openDirectly
    ? t('Открыть настройки', 'Open settings')
    : mic
      ? t('Разрешить микрофон', 'Allow microphone')
      : keys
        ? input
          ? t('Разрешить мониторинг', 'Allow input monitoring')
          : t('Разрешить вставку', 'Allow insertion')
        : t('Разрешить звук', 'Allow audio')
  const canAdvance = ready || silent
  const shortcut = shortcutLabel(s.prefs.hotkey, s.mac)
  const actionLabel = last ? t('Готово', 'Done') : t('Дальше', 'Next')
  const checkLabel = mic
    ? t('Проверить микрофон', 'Test microphone')
    : t('Проверить звук', 'Check audio')
  useEffect(() => {
    if (!mic || !allowed || permissionOnly) return
    let mounted = true
    void call<typeof devices>({ op: 'microphones' }, () => {}).then((items) => {
      if (items && mounted) setDevices(items)
    })
    return () => {
      mounted = false
    }
  }, [mic, allowed, permissionOnly])
  useEffect(() => {
    if (!s.mac || s.outsideApplications || ready || (!keys && allowed)) return
    const timers: number[] = []
    function clear() {
      for (const id of timers.splice(0)) clearTimeout(id)
    }
    function recheck() {
      clear()
      for (const ms of [300, 1500])
        timers.push(
          window.setTimeout(() => {
            if (document.hasFocus()) void call({ op: 'permissions' }, () => {})
          }, ms),
        )
    }
    window.addEventListener('focus', recheck)
    recheck()
    return () => {
      clear()
      window.removeEventListener('focus', recheck)
    }
  }, [s.mac, s.outsideApplications, ready, keys, allowed])
  async function check() {
    if (source === 'keys') return
    setChecking(true)
    setTested(false)
    await run({ op: 'check', source })
    setTested(true)
    setChecking(false)
  }
  async function authorize() {
    await run({ op: 'access', what: source })
    request(target)
  }
  const settings = () => {
    request(target)
    void run({ op: 'permissionSettings', what: source })
  }
  const reset = async () => {
    await run({
      op: 'repairAccess',
      what: source,
      issue: keys ? (input ? 'input' : 'accessibility') : undefined,
    })
    setRepair(undefined)
    request(target)
  }
  const skip = keys ? t('Настроить позже', 'Set up later') : t('Пропустить', 'Skip')
  const canSkip =
    !last &&
    !ready &&
    !silent &&
    (keys || goal === 'access' || goal === 'meeting' || source === 'system')
  const title =
    mic && (permissionOnly || needMac)
      ? t('Разрешите доступ к микрофону', 'Allow microphone access')
      : mic
        ? t('Проверьте микрофон', 'Check your microphone')
        : keys
          ? t('Вставка текста в приложения', 'Type in other apps')
          : t('Проверьте звук собеседников', 'Check meeting audio')
  return (
    <>
      <div className="guide-step">
        <h3>{title}</h3>
        {s.mac && s.outsideApplications && !ready ? (
          <>
            <p>
              {t(
                `Перенесите ${app} в «Программы». Откройте её оттуда, чтобы macOS запомнила разрешения для этой копии.`,
                `Move ${app} to Applications and open it there so macOS remembers permissions for this copy.`,
              )}
            </p>
            <Next disabled={busy} onClick={() => void run({ op: 'moveToApplications' })}>
              {t('Перенести в «Программы»', 'Move to Applications')}
            </Next>
          </>
        ) : (
          <>
            {keys && !listen ? (
              <p>
                {t(
                  'Включите сочетание клавиш, чтобы диктовать в почте, чате или документе.',
                  'Enable shortcuts to dictate in an email, chat or document.',
                )}
              </p>
            ) : needMac ? (
              <>
                <p>
                  {mic
                    ? goal === 'dictation'
                      ? t(
                          'Микрофон нужен для вашего голоса. Запись экрана включать не нужно.',
                          'The microphone picks up your voice. Screen recording can stay off.',
                        )
                      : t('Микрофон записывает ваш голос.', 'The microphone captures your voice.')
                    : keys
                      ? input
                        ? t(
                            'macOS отдельно запрашивает доступ к клавишам диктовки.',
                            'macOS also needs permission to detect your dictation shortcut.',
                          )
                        : t(
                            'Разрешите приложению вставлять надиктованный текст туда, где стоит курсор.',
                            'macOS needs your permission to insert text at the cursor.',
                          )
                      : t(
                          'Разрешите записывать звук приложений. Изображение экрана не сохраняется.',
                          'Allow app audio capture. Screen images are not saved.',
                        )}
                </p>
                <ol className="guide-instructions">
                  <li>{t(`Нажмите «${permissionLabel}».`, `Click “${permissionLabel}”.`)}</li>
                  <li>
                    {askMic
                      ? t(
                          `В запросе macOS разрешите ${app} использовать микрофон.`,
                          `When prompted by macOS, allow ${app} to use your microphone.`,
                        )
                      : t(
                          `В разделе «${section}» включите ${app}. Если нужно, подтвердите изменение паролем Mac.`,
                          `Turn on ${app} under “${section}”. Enter your Mac password if prompted.`,
                        )}
                  </li>
                  <li>
                    {t(
                      'Вернитесь в это окно. Доступ проверится автоматически.',
                      'Return to this window. We’ll check access automatically.',
                    )}
                  </li>
                </ol>
              </>
            ) : keys ? (
              <>
                {ready ? (
                  <div className="guide-status good" role="status">
                    <Check size={16} />
                    {t('Горячие клавиши работают', 'Shortcuts are active')}
                  </div>
                ) : (
                  <p>
                    {t(
                      'Проверим, реагирует ли Resona на сочетание клавиш.',
                      'Check whether Resona can listen for your shortcut.',
                    )}
                  </p>
                )}
                {s.mac && allowed ? (
                  <>
                    <div className="guide-tip guide-fn">
                      <p>
                        {t(
                          'В настройках клавиатуры для Fn или клавиши глобуса выберите «Действие не требуется».',
                          'In Keyboard settings, set the Fn or Globe key action to “Do Nothing”.',
                        )}
                      </p>
                      <button
                        className="secondary"
                        disabled={busy}
                        onClick={() => void run({ op: 'keyboardSettings' })}
                      >
                        <Keyboard size={15} />
                        {t('Клавиатура', 'Keyboard')}
                      </button>
                    </div>
                    <DictationBindings
                      hotkey={s.prefs.hotkey}
                      handsFreeHotkey={s.prefs.handsFreeHotkey}
                      mac
                      native={ready}
                      disabled={busy}
                      change={(mode, value) => void run({ op: 'dictationShortcut', mode, value })}
                    />
                  </>
                ) : !s.mac ? (
                  <div className="guide-keys">
                    <div>
                      <kbd>{shortcut}</kbd>
                      <span>
                        {t(
                          'Удерживайте, пока говорите. Отпустите для вставки.',
                          'Hold while speaking. Release to insert the text.',
                        )}
                      </span>
                    </div>
                    <div>
                      <kbd>{shortcutLabel(s.prefs.handsFreeHotkey, s.mac)}</kbd>
                      <span>
                        {t(
                          'Нажмите один раз для старта и ещё раз для вставки.',
                          'Press once to start and again to insert the text.',
                        )}
                      </span>
                    </div>
                  </div>
                ) : null}
              </>
            ) : permissionOnly ? (
              <div className="guide-status good" role="status">
                <Check size={16} />
                {t('Доступ к микрофону разрешён', 'Microphone access granted')}
              </div>
            ) : (
              <>
                <p>
                  {mic
                    ? t(
                        'Нажмите «Проверить микрофон» и скажите пару слов. Проверка длится до трёх секунд, звук не сохранится.',
                        'Click Test microphone and say a few words. The check takes up to three seconds and saves no audio.',
                      )
                    : t(
                        'Включите музыку или видео на компьютере и нажмите «Проверить звук». Запись не сохранится.',
                        'Play music or a video on your computer, then click Check audio. Nothing is saved.',
                      )}
                </p>
                {mic && (
                  <div className="guide-device">
                    <span>{t('Микрофон', 'Microphone')}</span>
                    <Select
                      aria-label={t('Микрофон', 'Microphone')}
                      disabled={busy}
                      value={s.prefs.micId ?? ''}
                      onChange={(event) => {
                        setTested(false)
                        void run({ op: 'microphone', id: event.target.value })
                      }}
                    >
                      <option value="">{t('Системный по умолчанию', 'System default')}</option>
                      {s.prefs.micId && !devices.some((d) => d.id === s.prefs.micId) && (
                        <option value={s.prefs.micId} disabled>
                          {t('Устройство недоступно', 'Device unavailable')}
                        </option>
                      )}
                      {devices.map((d) => (
                        <option key={d.id} value={d.id}>
                          {d.name}
                        </option>
                      ))}
                    </Select>
                  </div>
                )}
                <div role="status" aria-live="polite">
                  {checking ? (
                    <span className="guide-status">
                      <Spinner size={15} />
                      {t('Слушаем…', 'Listening…')}
                    </span>
                  ) : ready ? (
                    <span className="guide-status good">
                      <Check size={15} />
                      {mic
                        ? t('Ваш голос слышно', 'Your voice was detected')
                        : t('Звук приложений слышно', 'App audio detected')}
                    </span>
                  ) : silent ? (
                    <p>
                      {mic
                        ? t(
                            'Микрофон подключён, но голоса не слышно. Проверьте, не выключен ли звук, или выберите другой микрофон.',
                            'The microphone is connected, but we heard no voice. Check mute or choose another microphone.',
                          )
                        : t(
                            'Звука пока нет. Включите воспроизведение и попробуйте ещё раз.',
                            'No audio yet. Start playback and try again.',
                          )}
                    </p>
                  ) : missing ? (
                    <p>
                      {mic
                        ? t(
                            'Микрофон недоступен. Проверьте подключение и разрешения.',
                            'Microphone unavailable. Check the connection and permissions.',
                          )
                        : t(
                            'Не удалось получить звук приложений. Проверьте устройство вывода.',
                            'No app audio received. Check your output device.',
                          )}
                    </p>
                  ) : null}
                </div>
                {missing && !s.mac && (
                  <div className="guide-tip">
                    {mic && (
                      <p>
                        {t(
                          'Нажмите «Доступ к микрофону». Включите доступ для устройства, приложений и классических приложений. Отдельной строки Resona может не быть. Вернитесь и повторите проверку.',
                          'Click Microphone access. Allow microphone access for the device, apps and desktop apps. Resona may not be listed separately. Return here and test again.',
                        )}
                      </p>
                    )}
                    <button onClick={settings} disabled={busy}>
                      {mic
                        ? t('Доступ к микрофону', 'Microphone access')
                        : t('Настройки звука', 'Sound settings')}
                      <ArrowUpRight size={14} />
                    </button>
                  </div>
                )}
              </>
            )}
            <div className="guide-actions">
              {canSkip && (
                <button className="quiet" disabled={busy} onClick={permissionOnly ? skipMicTest : next}>
                  {skip}
                </button>
              )}
              {keys && !listen ? (
                <Next
                  disabled={busy}
                  onClick={() => void run({ op: 'settings', prefs: { listen: true } })}
                >
                  {t('Включить диктовку', 'Enable dictation')}
                </Next>
              ) : needMac ? (
                <>
                  {requested && (
                    <button
                      className="secondary"
                      disabled={busy}
                      onClick={() => void run({ op: 'permissions' })}
                    >
                      {t('Проверить', 'Check again')}
                    </button>
                  )}
                  <Next disabled={busy} onClick={openDirectly ? settings : authorize}>
                    {busy ? <Spinner size={15} /> : <ArrowUpRight size={15} />}
                    {permissionLabel}
                  </Next>
                </>
              ) : permissionOnly ? (
                <Next disabled={busy} onClick={next} />
              ) : keys ? (
                ready ? (
                  <Next disabled={busy} onClick={next}>
                    {actionLabel}
                  </Next>
                ) : (
                  <Next disabled={busy} onClick={() => void run({ op: 'permissions' })}>
                    {t('Проверить клавиши', 'Check shortcuts')}
                  </Next>
                )
              ) : (
                <>
                  <button
                    type="button"
                    className={canAdvance ? 'quiet' : 'primary'}
                    disabled={busy}
                    onClick={check}
                  >
                    <RefreshCw size={15} />
                    {tested ? t('Проверить ещё раз', 'Test again') : checkLabel}
                  </button>
                  {canAdvance && (
                    <Next disabled={busy} onClick={next}>
                      {actionLabel}
                    </Next>
                  )}
                </>
              )}
            </div>
          </>
        )}
      </div>
      {s.mac && !s.outsideApplications && !ready && (needMac || (retryKeys && listen) || missing) && (
        <div className="guide-trouble">
          <button className="quiet" onClick={() => setTrouble(!trouble)} aria-expanded={trouble}>
            {t('Не получается включить доступ?', "Can't enable access?")} <ChevronRight size={14} />
          </button>
          {trouble &&
            (canRepair && repair ? (
              <>
                <p>
                  {t(
                    `Сбросить разрешение «${section}» для ${app}? Это поможет, если переключатель включён для старой версии. Остальные разрешения сохранятся.`,
                    `Reset “${section}” for ${app}? This can help if access was granted to an older version. Other permissions stay in place.`,
                  )}
                </p>
                <div className="guide-actions">
                  <button className="secondary" disabled={busy} onClick={() => setRepair(undefined)}>
                    {t('Отмена', 'Cancel')}
                  </button>
                  <button className="primary danger" disabled={busy} onClick={reset}>
                    {t('Сбросить и запросить', 'Reset and request')}
                  </button>
                </div>
              </>
            ) : (
              <>
                <p>
                  {t(
                    `В «Системных настройках» откройте «${privacy}» → «${section}». Если ${app} уже включена, перезапустите приложение.`,
                    `Go to System Settings → ${privacy} → ${section}. If ${app} is already enabled, restart the app.`,
                  )}
                </p>
                {keys && (
                  <p>
                    {t(
                      `Если ${app} нет в списке, нажмите «+» и выберите приложение в папке «Программы».`,
                      `If ${app} is missing, click “+” and select the app in Applications.`,
                    )}
                  </p>
                )}
                <div className="guide-actions">
                  <button
                    className="secondary"
                    disabled={busy}
                    onClick={() => void run({ op: 'restart' })}
                  >
                    <RotateCcw size={14} />
                    {t('Перезапустить', 'Restart')}
                  </button>
                  {canRepair && (
                    <button disabled={busy} className="secondary" onClick={() => setRepair(target)}>
                      {t('Сбросить разрешение…', 'Reset permission…')}
                    </button>
                  )}
                </div>
              </>
            ))}
        </div>
      )}
    </>
  )
}

export function AccessGuide({
  s,
  initial,
  close,
  recover,
  onReturn,
}: {
  onReturn?: () => void
  s: GuideState
  initial?: GuideLocation
  close: () => void
  recover?: AccessKind
}) {
  const [includeMicPermission] = useState(
    () => s.mac && (initial?.step === 'micAccess' || !hasAudioAccess(s, 'mic')),
  )
  function entry(location?: GuideLocation): GuideLocation | undefined {
    return includeMicPermission && location?.step === 'mic' && !hasAudioAccess(s, 'mic')
      ? { ...location, step: 'micAccess' }
      : location
  }
  const [where, move] = useState(() => entry(initial))
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [reset, setReset] = useState(recover)
  const goal = where?.goal
  const steps = goal ? guideSteps(goal, s, includeMicPermission) : []
  const step =
    where &&
    (steps.includes(where.step)
      ? where.step
      : where.step === 'keys'
        ? steps[steps.indexOf('mic') + 1]
        : 'mic')
  const position = step ? steps.indexOf(step) : 0
  const permissionOnly = step === 'micAccess'
  const full = 'models' in s
  const original = full && s.originalLibrary
  const go = (location?: GuideLocation) => {
    setError('')
    setReset(undefined)
    move(entry(location))
  }
  useEffect(() => {
    if (full && goal && goal !== 'access' && step)
      rememberGuide({ goal, step, welcome: initial?.welcome }, original)
  }, [full, goal, step, original, initial?.welcome])
  const dismiss = () => {
    if (full) rememberGuide(undefined, original)
    close()
  }
  const run: GuideAction = async (command) => {
    setBusy(true)
    setError('')
    try {
      return await call(command, (message) => setError(translateMessage(message)))
    } finally {
      setBusy(false)
    }
  }
  const last = position === steps.length - 1
  const next = () => (goal && !last ? go({ goal, step: steps[position + 1] }) : dismiss())
  const back = () => {
    if (full) rememberGuide(undefined, original)
    if (onReturn) onReturn()
    else go()
  }
  const title =
    goal === 'dictation'
      ? t('Настройка диктовки', 'Set up dictation')
      : goal === 'meeting'
        ? t('Звук встреч', 'Meeting audio')
        : t('Настроить по шагам', 'Step-by-step setup')
  const navigation =
    goal && step ? (
      <div className="guide-navigation">
        {(position > 0 || !initial || onReturn) && (
          <IconButton
            label={t('Назад', 'Back')}
            disabled={busy || !!(full && s.dictationId)}
            onClick={() => (position > 0 ? go({ goal, step: steps[position - 1] }) : back())}
          >
            <ArrowLeft size={17} />
          </IconButton>
        )}
        <span>{t('Настроить по шагам', 'Step-by-step setup')}</span>
        <span className="guide-count">
          {t(`Шаг ${position + 1} из ${steps.length}`, `Step ${position + 1} of ${steps.length}`)}
        </span>
      </div>
    ) : undefined
  const content = (
    <div className="setup-guide" role="region" aria-label={title}>
      {initial?.welcome && (
        <header>
          {navigation}
          <IconButton label={t('Закрыть', 'Close')} onClick={dismiss}>
            <X size={17} />
          </IconButton>
        </header>
      )}
      {goal && step ? (
        <>
          <div className="guide-body" key={step} aria-live="polite">
            {step === 'meetingModel' && full ? (
              <ModelStep s={s} busy={busy} run={run} next={next} meeting />
            ) : step === 'model' && full ? (
              <ModelStep s={s} busy={busy} run={run} next={next} />
            ) : step === 'trial' && full ? (
              <TrialStep s={s} busy={busy} run={run} next={next} />
            ) : step !== 'model' && step !== 'meetingModel' && step !== 'trial' ? (
              <PermissionStep
                source={permissionOnly ? 'mic' : step}
                s={s}
                goal={goal}
                last={last}
                busy={busy}
                run={run}
                next={next}
                recover={(permissionOnly ? 'mic' : step) === reset}
                permissionOnly={permissionOnly}
                skipMicTest={() => go({ goal, step: steps[position + 2] })}
              />
            ) : null}
            {error && (
              <p className="guide-error" role="alert">
                {error}
              </p>
            )}
          </div>
        </>
      ) : (
        <GuideChoices
          dictation={() => go({ goal: 'dictation', step: 'mic' })}
          meeting={() => go({ goal: 'meeting', step: 'mic' })}
        />
      )}
    </div>
  )
  return initial?.welcome ? (
    content
  ) : (
    <Modal title={title} header={navigation} close={dismiss}>
      {content}
    </Modal>
  )
}
