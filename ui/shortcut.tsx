import {
  defaultDictationShortcut,
  defaultHandsFreeShortcut,
  formatDictationShortcut,
  shortcutFromKeyboardEvent,
} from '../desktop/dictation'

import { t } from '../desktop/i18n'
import { useEffect, useState } from 'react'
import { RotateCcw, X } from 'lucide-react'
import { call, IconButton, toast } from './common'
const symbols: Record<string, string> = {
  Command: '⌘',
  Alt: '⌥',
  Control: '⌃',
  Shift: '⇧',
}
export function Shortcut({
  label,
  value,
  mac,
  change,
}: {
  label: string
  value: string
  mac: boolean
  change: (key: string) => void
}) {
  const [active, setActive] = useState(false)
  useEffect(() => {
    if (!active) return
    void call({ op: 'captureKeys', active: true })
    return () => {
      void call({ op: 'captureKeys', active: false })
    }
  }, [active])
  return (
    <div className="shortcut-input">
      <button
        className="key-entry"
        aria-label={label}
        aria-pressed={active}
        onBlur={() => setActive(false)}
        onClick={() => setActive(!active)}
        onKeyDown={(e) => {
          if (!active) return
          e.stopPropagation()
          if (e.key === 'Tab') {
            setActive(false)
            return
          }
          e.preventDefault()
          if (e.repeat || ['Control', 'Alt', 'Shift', 'Meta'].includes(e.key)) return
          if (e.key === 'Escape') {
            setActive(false)
            return
          }
          if (e.key === 'Backspace' || e.key === 'Delete') {
            change('')
            setActive(false)
            return
          }
          const key = e.code.replace(/^(Key|Digit)/, '')
          const mods = [
            mac && e.metaKey && 'Command',
            e.ctrlKey && 'Control',
            e.altKey && 'Alt',
            e.shiftKey && 'Shift',
          ].filter(Boolean)
          if (
            !mods.length ||
            (mods.length === 1 && e.shiftKey) ||
            !/^([A-Z0-9]|Space|F[1-7]|F11|F12)$/.test(key)
          ) {
            toast(
              mac
                ? t(
                    'Используйте букву или цифру вместе с ⌘, ⌥ или ⌃',
                    'Use a letter or number with ⌘, ⌥ or ⌃',
                  )
                : t(
                    'Используйте букву или цифру вместе с Ctrl или Alt',
                    'Use a letter or number with Ctrl or Alt',
                  ),
            )
            return
          }
          change([...mods, key].join('+'))
          setActive(false)
        }}
      >
        {active
          ? t('Нажмите сочетание', 'Press shortcut')
          : value
            ? value
                .split('+')
                .map((k) => (
                  <kbd key={k}>
                    {k === 'Space'
                      ? t('Пробел', 'Space')
                      : mac
                        ? symbols[k] || k
                        : k === 'Control'
                          ? 'Ctrl'
                          : k}
                  </kbd>
                ))
            : t('Назначить', 'Set shortcut')}
      </button>
      {value && (
        <IconButton
          label={t('Снять сочетание · ', 'Remove shortcut · ') + label}
          onClick={() => change('')}
        >
          <X size={14} />
        </IconButton>
      )}
    </div>
  )
}

export function shortcutLabel(key: string, mac: boolean) {
  return formatDictationShortcut(key, mac).replace(/\bSpace\b/g, t('Пробел', 'Space'))
}
export function DictationShortcut({
  value,
  mac,
  change,
  disabled,
  native,
  mode = 'hold',
}: {
  value: string
  mac: boolean
  change: (shortcut: string) => void
  disabled: boolean
  native: boolean
  mode?: 'hold' | 'handsFree'
}) {
  const [active, setActive] = useState(false)
  const initial = (mode === 'handsFree' ? defaultHandsFreeShortcut : defaultDictationShortcut)(
    mac ? 'darwin' : 'win32',
  )
  useEffect(() => {
    if (!active) return
    let cancelled = false
    const cancel = () => setActive(false)
    window.addEventListener('blur', cancel)
    const timeout = setTimeout(cancel, 20000)
    if (!native) void call({ op: 'captureKeys', active: true })
    if (native)
      void call<string | null>({ op: 'captureDictation' }).then((key) => {
        if (cancelled) return
        if (key) change(key)
        cancel()
      })
    return () => {
      cancelled = true
      window.removeEventListener('blur', cancel)
      clearTimeout(timeout)
      if (native) void call({ op: 'cancelDictationCapture' })
      else void call({ op: 'captureKeys', active: false })
    }
  }, [active, native])
  return (
    <div className="shortcut-input">
      <button
        className="key-entry"
        disabled={disabled}
        aria-label={
          mode === 'handsFree'
            ? t('Диктовка без рук', 'Hands-free dictation')
            : t('Диктовка с удержанием', 'Hold to dictate')
        }
        aria-pressed={active}
        onClick={() => setActive(!active)}
        onBlur={() => setActive(false)}
        onKeyDown={(e) => {
          if (!active) return
          e.stopPropagation()
          if (e.key === 'Tab') {
            setActive(false)
            return
          }
          e.preventDefault()
          if (e.key === 'Escape') {
            setActive(false)
            return
          }
          if (e.repeat) return
          const key = shortcutFromKeyboardEvent(e.nativeEvent, mac ? 'darwin' : 'win32')
          if (!key) {
            if (['Control', 'Alt', 'Shift', 'Meta'].includes(e.key)) return
            toast(
              t(
                'Добавьте клавишу-модификатор к букве или цифре.',
                'Include a modifier with a letter or digit.',
              ),
            )
            return
          }
          change(key)
          setActive(false)
        }}
      >
        {active ? t('Нажмите сочетание', 'Press shortcut') : <kbd>{shortcutLabel(value, mac)}</kbd>}
      </button>
      {value !== initial && (
        <IconButton
          disabled={disabled || active}
          label={t('Вернуть ', 'Restore ') + shortcutLabel(initial, mac)}
          onClick={() => change(initial)}
        >
          <RotateCcw size={14} />
        </IconButton>
      )}
    </div>
  )
}

export function DictationRows({
  hotkey,
  handsFreeHotkey,
  mac,
  native,
  disabled = false,
  change,
}: {
  hotkey: string
  handsFreeHotkey: string
  mac: boolean
  native: boolean
  disabled?: boolean
  change: (mode: 'hold' | 'handsFree', key: string) => void
}) {
  return (
    <>
      <div className="dictation-binding">
        <span>{t('Диктовка с удержанием', 'Hold to dictate')}</span>
        <DictationShortcut
          value={hotkey}
          mac={mac}
          native={native}
          disabled={disabled}
          change={(key) => change('hold', key)}
        />
      </div>
      <div className="dictation-binding">
        <span>
          {t('Диктовка без рук', 'Hands-free dictation')}
          <small>{t('Нажать ещё раз — остановить', 'Press again to stop')}</small>
        </span>
        <DictationShortcut
          value={handsFreeHotkey}
          mac={mac}
          native={native}
          disabled={disabled}
          mode="handsFree"
          change={(key) => change('handsFree', key)}
        />
      </div>
    </>
  )
}
export function DictationBindings(props: Parameters<typeof DictationRows>[0]) {
  return (
    <>
      <h2>{t('Клавиши диктовки', 'Dictation shortcuts')}</h2>
      <div className="dictation-bindings group">
        <DictationRows {...props} />
      </div>
    </>
  )
}
