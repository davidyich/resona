import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  defaultDictationShortcut,
  defaultHandsFreeShortcut,
  dictationStartsHandsFree,
  initialDictationShortcut,
  initialHandsFreeShortcut,
  nativeShortcut,
  normalizeDictationShortcut,
  shortcutFromKeyboardEvent,
  shortcutFromNative,
  shortcutsCollide,
} from '../desktop/dictation'

test('Windows has independent hold and hands-free defaults, migrating previous defaults once', () => {
  assert.equal(defaultDictationShortcut('win32'), 'Control+Meta')
  assert.equal(defaultHandsFreeShortcut('win32'), 'Alt+KeyD')
  for (const value of ['', undefined, 'invalid', 'Fn', 'Alt+KeyD', 'F8', 8])
    assert.equal(initialDictationShortcut(value, 'win32'), 'Control+Meta')
  for (const value of ['Control+Alt+KeyQ', 'Meta+KeyD', 'F9'])
    assert.equal(initialDictationShortcut(value, 'win32'), value)
  assert.equal(initialDictationShortcut(9, 'win32'), 'F9')
  // An explicitly configured shortcut in the new two-binding settings survives restart.
  assert.equal(initialDictationShortcut('Alt+KeyD', 'win32', true), 'Alt+KeyD')
  assert.equal(initialDictationShortcut('F8', 'win32', true), 'F8')
  assert.equal(initialHandsFreeShortcut('', 'Control+Meta', 'win32'), 'Alt+KeyD')
  assert.equal(initialHandsFreeShortcut('Control+KeyJ', 'Control+Meta', 'win32'), 'Control+KeyJ')
})

test('Ctrl+Win supports both physical sides and round-trips through the native protocol', () => {
  const event = {
    code: 'MetaRight',
    ctrlKey: true,
    altKey: false,
    shiftKey: false,
    metaKey: true,
    getModifierState: () => false,
  }
  for (const code of ['MetaLeft', 'MetaRight', 'ControlLeft', 'ControlRight'])
    assert.equal(shortcutFromKeyboardEvent({ ...event, code }, 'win32'), 'Control+Meta')
  assert.equal(shortcutFromKeyboardEvent({ ...event, altKey: true }, 'win32'), undefined)
  assert.equal(normalizeDictationShortcut('Control+Meta', 'win32'), 'Control+Meta')
  assert.equal(normalizeDictationShortcut('Control+Meta', 'darwin'), undefined)
  assert.equal(normalizeDictationShortcut('Meta', 'win32'), undefined)
  assert.deepEqual(nativeShortcut('Control+Meta', false), { code: -1, mask: 6 })
  assert.equal(shortcutFromNative(-1, 6, false), 'Control+Meta')
  assert.equal(shortcutFromNative(-1, 2, false), undefined)
})

test('Alt+D uses physical D across layouts and keeps AltGr separate', () => {
  const event = {
    code: 'KeyD',
    ctrlKey: false,
    altKey: true,
    shiftKey: false,
    metaKey: false,
    getModifierState: () => false,
  }
  assert.equal(shortcutFromKeyboardEvent(event, 'win32'), 'Alt+KeyD')
  assert.equal(shortcutFromKeyboardEvent({ ...event, ctrlKey: true }, 'win32'), 'Control+Alt+KeyD')
  assert.deepEqual(nativeShortcut('Alt+KeyD', false), { code: 0x20, mask: 1 })
  assert.equal(shortcutFromNative(0x20, 1, false), 'Alt+KeyD')
  assert.equal(shortcutFromNative(0x42, 0, false), 'F8')
})

test('Native hold starts in hold mode on both systems and macOS preserves Fn and Fn+Space', () => {
  assert.equal(dictationStartsHandsFree(false, 1), false)
  assert.equal(dictationStartsHandsFree(false), true)
  assert.equal(dictationStartsHandsFree(true, 1), false)
  assert.equal(dictationStartsHandsFree(true), true)
  assert.equal(initialDictationShortcut('', 'darwin'), 'Fn')
  assert.equal(initialDictationShortcut(8, 'darwin'), 'Fn')
  assert.equal(defaultHandsFreeShortcut('darwin'), 'Fn+Space')
  assert.deepEqual(nativeShortcut('Fn', true), { code: 63, mask: 0 })
  assert.deepEqual(nativeShortcut('Fn+Space', true), { code: 49, mask: 16 })
  assert.equal(shortcutFromNative(49, 16, true), 'Fn+Space')
  assert.equal(
    shortcutFromKeyboardEvent(
      {
        code: 'Space',
        ctrlKey: false,
        altKey: false,
        shiftKey: false,
        metaKey: false,
        getModifierState: (name: string) => name === 'Fn',
      },
      'darwin',
    ),
    'Fn+Space',
  )
})

test('Hold, hands-free and meeting actions cannot share a combination', () => {
  assert.equal(shortcutsCollide('Control+Meta', 'Alt+KeyD'), false)
  assert.equal(shortcutsCollide('Fn', 'Fn+Space'), false)
  assert.equal(shortcutsCollide('Alt+KeyD', 'Alt+KeyD'), true)
  assert.equal(shortcutsCollide('Control+KeyD', 'Alt+KeyD', ['Control+D']), true)
  assert.equal(shortcutsCollide('Fn', 'Meta+KeyJ', ['Command+J']), true)
  assert.equal(shortcutsCollide('Fn', 'Fn+Space', ['Alt+J', '', '']), false)
  assert.equal(initialHandsFreeShortcut('', 'Fn+Space', 'darwin'), 'Fn+Enter')
  assert.equal(initialHandsFreeShortcut('', 'Alt+KeyD', 'win32'), 'Control+Alt+KeyD')
  assert.equal(initialHandsFreeShortcut('', 'Control+Meta', 'win32', ['Alt+D']), 'Control+Alt+KeyD')
})
