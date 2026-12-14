import { Spinner } from './spinner'
import { useState, useId } from 'react'
import {
  Check,
  ArrowUpRight,
  RefreshCw,
  RotateCcw,
  Mic,
  Keyboard,
  Volume2,
  AudioLines,
  ChevronRight,
} from 'lucide-react'
import type { AccessState } from '../desktop/domain'
import { keyPrivacyLabel } from '../desktop/key-access'
import { t } from '../desktop/i18n'
import { act, call, Modal } from './common'
import { Segments } from './controls'
import { shortcutLabel } from './shortcut'

export type AccessKind = 'mic' | 'keys' | 'system'
export function AccessGuide({
  s,
  close,
  check,
  checking,
  recover,
}: {
  s: AccessState
  recover?: AccessKind
  close: () => void
  check: (onError: (message: string) => void) => Promise<void>
  checking: boolean
}) {
  const panelId = useId()
  const [resetTarget, setResetTarget] = useState(recover === 'keys' ? s.permissions.issue : recover)
  const [working, setWorking] = useState(false)
  const [error, showError] = useState('')
  const input = s.permissions.issue === 'input'
  const steps = [
    {
      id: 'mic',
      Icon: Mic,
      label: t('Микрофон', 'Microphone'),
      ready: s.permissions.mic === 'granted' || s.verified.mic,
      section: t('Микрофон', 'Microphone'),
    },
    {
      id: 'keys',
      Icon: Keyboard,
      label: t('Диктовка', 'Dictation'),
      ready: s.permissions.hook,
      section: input
        ? t('Мониторинг ввода', 'Input Monitoring')
        : keyPrivacyLabel(s.permissions.keyPane),
    },
    {
      id: 'system',
      Icon: Volume2,
      label: t('Система', 'System'),
      ready: s.permissions.system === 'granted' || s.verified.system,
      section: t('Запись экрана и системного звука', 'Screen & System Audio Recording'),
    },
    {
      id: 'test',
      Icon: AudioLines,
      label: t('Проверка', 'Test'),
      ready: s.signal.mic && s.signal.system,
      section: t('Проверка звука', 'Audio check'),
    },
  ] as const
  const next =
    steps.find((item) => !item.ready && (item.id !== 'keys' || s.prefs.listen !== false))?.id ?? 'test'
  const [step, select] = useState<AccessKind | 'test'>(recover ?? next)
  const current = steps.find((x) => x.id === step)!
  const disabled = working || checking
  const target = step === 'keys' ? s.permissions.issue : step
  const checkListener = step === 'keys' && (s.permissions.issue === 'failed' || s.permissions.keys)
  const repair = !!resetTarget && resetTarget === target && !checkListener
  function go(id: typeof step) {
    showError('')
    select(id)
    setResetTarget(undefined)
  }
  async function request() {
    if (step === 'test') return
    showError('')
    setWorking(true)
    try {
      await call(
        repair
          ? {
              op: 'repairAccess',
              what: step,
              issue: step === 'keys' ? (input ? 'input' : 'accessibility') : undefined,
            }
          : checkListener
            ? { op: 'permissions' }
            : { op: 'access', what: step },
        showError,
      )
      setResetTarget(undefined)
    } finally {
      setWorking(false)
    }
  }
  return (
    <Modal title={t('Доступы на Mac', 'Set up Mac permissions')} close={close}>
      <div className="access-guide">
        <Segments
          label={t('Шаги настройки', 'Setup steps')}
          panelId={panelId}
          disabled={disabled}
          options={steps.map(({ id, label, Icon, ready }) => ({
            id,
            label,
            icon: ready ? (
              <Check className="guide-check" size={15} aria-hidden />
            ) : (
              <Icon size={15} aria-hidden />
            ),
            hint: ready ? t('Готово', 'Ready') : undefined,
          }))}
          value={step}
          onChange={go}
        />
        <section role="tabpanel" id={panelId} aria-label={current.label}>
          {step === 'test' ? (
            <>
              <p>
                {t(
                  'Включите музыку и скажите пару слов. Проверка длится 3 секунды, звук не сохраняется.',
                  'Play music and say a few words. The 3-second test saves no audio.',
                )}
              </p>
              {steps.slice(0, 3).map(({ label, id, ready }) => (
                <div key={id} className="guide-result">
                  <span>{label}</span>
                  {id === 'mic' || id === 'system' ? (
                    <b>
                      {checking
                        ? t('Слушаем…', 'Listening…')
                        : s.signal[id]
                          ? t('Слышно', 'Audio detected')
                          : s.verified[id]
                            ? t('Тишина', 'Silent')
                            : ready
                              ? t('Есть доступ', 'Allowed')
                              : t('Нет доступа', 'No access')}
                    </b>
                  ) : (
                    <b>
                      {s.prefs.listen === false
                        ? t('Выключена', 'Off')
                        : ready
                          ? t('Клавиши работают', 'Shortcut ready')
                          : s.permissions.issue === 'failed'
                            ? t('Ошибка запуска', 'Listener error')
                            : s.permissions.keys
                              ? t('Есть доступ', 'Allowed')
                              : t('Нет доступа', 'No access')}
                    </b>
                  )}
                </div>
              ))}
              {s.prefs.listen !== false && s.permissions.hook && (
                <p>
                  {t(
                    'Для проверки диктовки удерживайте в поле ввода ',
                    'To test dictation, focus a text field and hold ',
                  )}
                  <kbd>{shortcutLabel(s.prefs.hotkey, true)}</kbd>. {t('Без рук: ', 'Hands-free: ')}
                  <kbd>{shortcutLabel(s.prefs.handsFreeHotkey, true)}</kbd>.
                </p>
              )}
            </>
          ) : current.ready ? (
            <p className="guide-success">
              <Check size={16} />
              {step === 'keys'
                ? t('Обработчик клавиш подключён.', 'The shortcut listener is active.')
                : t('Resona получила доступ.', 'Access granted.')}
            </p>
          ) : s.outsideApplications ? (
            <p>
              {t(
                'Перенесите Resona в «Программы» и откройте её оттуда.',
                'Move Resona to Applications and open it there.',
              )}
            </p>
          ) : step === 'keys' && s.prefs.listen === false ? (
            <p>
              {t(
                'Включите диктовку в «Настройки → Клавиши и доступ».',
                'Enable dictation in Settings → Shortcuts & access.',
              )}
            </p>
          ) : checkListener ? (
            <>
              <h3>
                {s.permissions.keys
                  ? t('Доступ есть', 'Access granted')
                  : t(
                      'Не удалось запустить обработчик клавиш',
                      'The shortcut listener could not start',
                    )}
              </h3>
              <p>
                {t(
                  'Повторите проверку клавиш. Если они не заработают, перезапустите Resona.',
                  'Check the shortcuts again. If they still don’t work, restart Resona.',
                )}
              </p>
            </>
          ) : repair ? (
            <>
              <h3>{t('Сбросить разрешение?', 'Reset permission?')}</h3>
              <p>
                {t(
                  `Переключатель может оставаться включённым для старой версии. Resona проверит доступ и при необходимости сбросит только своё разрешение в разделе «${current.section}».`,
                  `The switch may still be on for an older version. Resona will recheck access and reset only its own permission in “${current.section}” if needed.`,
                )}
              </p>
              <p>
                {t(
                  'Затем разрешите доступ для Resona из «Программ».',
                  'Then allow the copy of Resona in Applications.',
                )}
              </p>
            </>
          ) : (
            <>
              <h3>
                {step === 'mic' ? t('Запись вашего голоса', 'Record your voice') : current.section}
              </h3>
              <p>
                {step === 'system'
                  ? t(
                      'Записывает звук приложений и собеседников. Изображение экрана не сохраняется.',
                      'Records app audio and other voices. Screen images are discarded.',
                    )
                  : step === 'keys'
                    ? input
                      ? t('Распознаёт клавиши диктовки.', 'Detects the dictation shortcut.')
                      : t(
                          'Включите Resona в этом разделе системных настроек для работы клавиш и вставки текста. Вернитесь сюда для проверки.',
                          'Enable Resona in this section of System Settings for shortcuts and text insertion. Come back here to check access.',
                        )
                    : t(
                        'Записывает ваш голос для встреч, заметок и диктовки.',
                        'Captures your voice for meetings, notes and dictation.',
                      )}
              </p>
              {target && target !== 'test' && target !== 'failed' && (
                <button
                  className="quiet guide-repair"
                  disabled={disabled}
                  onClick={() => setResetTarget(target)}
                >
                  {t('Уже включено, но доступа нет', 'Already enabled but still unavailable')}
                  <ChevronRight size={14} />
                </button>
              )}
            </>
          )}
          {error && (
            <p className="guide-error" role="alert">
              {error}
            </p>
          )}
        </section>
        <div className="actions">
          {repair ? (
            <button disabled={disabled} className="secondary" onClick={() => go(step)}>
              {t('Назад', 'Back')}
            </button>
          ) : (
            <button
              className="quiet guide-restart"
              data-hint={t(
                'Если macOS попросила перезапуск или статус не обновился',
                'If macOS asks or the status hasn’t changed',
              )}
              disabled={disabled}
              onClick={() => void call({ op: 'restart' }, showError)}
            >
              <RotateCcw size={14} />
              {t('Перезапустить', 'Restart')}
            </button>
          )}
          {step === 'test' ? (
            <button
              className="primary"
              onClick={() => {
                showError('')
                void check(showError)
              }}
              disabled={disabled}
            >
              {checking ? <Spinner size={15} /> : <RefreshCw size={15} />}
              {t('Проверить звук', 'Check audio')}
            </button>
          ) : current.ready || (step === 'keys' && s.prefs.listen === false) ? (
            <button className="primary" onClick={() => go(next)} disabled={disabled}>
              {t('Дальше', 'Next')}
            </button>
          ) : s.outsideApplications ? (
            <button className="primary" onClick={act({ op: 'moveToApplications' })}>
              {t('Перенести', 'Move')}
            </button>
          ) : (
            <button
              className={repair ? 'primary danger' : 'primary'}
              onClick={request}
              disabled={disabled}
            >
              {working ? <Spinner size={15} /> : <ArrowUpRight size={15} />}
              {repair
                ? t('Сбросить и запросить', 'Reset and request')
                : checkListener
                  ? t('Проверить', 'Check')
                  : t('Разрешить', 'Allow')}
            </button>
          )}
        </div>
      </div>
    </Modal>
  )
}
