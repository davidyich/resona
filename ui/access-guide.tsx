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
}: {
  s: AccessState
  close: () => void
  check: (onError: (message: string) => void) => Promise<void>
  checking: boolean
}) {
  const panelId = useId()
  const [repair, setRepair] = useState(false)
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
        : t('Универсальный доступ', 'Accessibility'),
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
  const [step, select] = useState<AccessKind | 'test'>(next)
  const current = steps.find((x) => x.id === step)!
  const disabled = working || checking
  function go(id: typeof step) {
    showError('')
    select(id)
    setRepair(false)
  }
  async function request() {
    if (step === 'test') return
    showError('')
    setWorking(true)
    try {
      await call({ op: repair ? 'repairAccess' : 'access', what: step }, showError)
      setRepair(false)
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
                'Включите диктовку в «Настройки → Клавиши».',
                'Enable dictation in Settings → Shortcuts.',
              )}
            </p>
          ) : repair ? (
            <>
              <h3>{t('Сбросить разрешение?', 'Reset permission?')}</h3>
              <p>
                {t('Resona заново запросит доступ к разделу «', 'Resona will request access to “')}
                {current.section}
                {t('».', '”.')}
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
                          'Вставляет текст в поле под курсором.',
                          'Inserts dictated text at the cursor.',
                        )
                    : t(
                        'Записывает ваш голос для встреч, заметок и диктовки.',
                        'Captures your voice for meetings, notes and dictation.',
                      )}
              </p>
              <button
                className="quiet guide-repair"
                disabled={disabled}
                onClick={() => setRepair(true)}
              >
                {t('Уже включено, но доступа нет', 'Already enabled but still unavailable')}
                <ChevronRight size={14} />
              </button>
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
            <button className="primary" onClick={request} disabled={disabled}>
              {working ? <Spinner size={15} /> : <ArrowUpRight size={15} />}
              {repair
                ? t('Сбросить и запросить', 'Reset and request')
                : step === 'keys' && s.permissions.issue === 'failed'
                  ? t('Проверить', 'Check')
                  : step !== 'keys' && s.permissions[step] === 'not-determined'
                    ? t('Разрешить', 'Allow')
                    : t('Открыть настройки', 'Open Settings')}
            </button>
          )}
        </div>
      </div>
    </Modal>
  )
}
