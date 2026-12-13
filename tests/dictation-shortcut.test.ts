import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  defaultDictationShortcut,
  dictationHandsFreeKey,
  dictationStartsHandsFree,
  initialDictationShortcut,
  nativeShortcut,
  normalizeDictationShortcut,
  shortcutFromKeyboardEvent,
  shortcutFromNative,
} from '../desktop/dictation'

test('Windows uses Alt+D for new or empty settings and preserves saved shortcuts', () => {
  assert.equal(defaultDictationShortcut('win32'), 'Alt+KeyD')
  for (const value of ['', undefined, 'invalid', 'Fn'])
    assert.equal(initialDictationShortcut(value, 'win32'), 'Alt+KeyD')
  for (const value of ['F8', 'Control+Alt+KeyQ', 'Meta+KeyD'])
    assert.equal(initialDictationShortcut(value, 'win32'), value)
  assert.equal(initialDictationShortcut(8, 'win32'), 'F8')
  assert.equal(initialDictationShortcut(9, 'win32'), 'F9')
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
  assert.deepEqual(nativeShortcut('Alt+KeyD', false), { code: 0x20, mask: 1, handsFree: 0x39 })
  assert.equal(shortcutFromNative(0x20, 1, false), 'Alt+KeyD')
  assert.equal(shortcutFromNative(0x42, 0, false), 'F8')
  assert.equal(normalizeDictationShortcut('Control+Meta', 'win32'), undefined)
})

test('Windows starts hands-free so release keeps dictation running; macOS preserves hold and lock', () => {
  assert.equal(dictationStartsHandsFree(false, 1), true)
  assert.equal(dictationStartsHandsFree(false), true)
  assert.equal(dictationStartsHandsFree(true, 1), false)
  assert.equal(dictationStartsHandsFree(true), true)
  assert.equal(initialDictationShortcut('', 'darwin'), 'Fn')
  assert.equal(initialDictationShortcut(8, 'darwin'), 'Fn')
  assert.equal(dictationHandsFreeKey('Fn'), 'Space')
  assert.equal(dictationHandsFreeKey('Fn+Space'), 'Enter')
  assert.deepEqual(nativeShortcut('Fn', true), { code: 63, mask: 0, handsFree: 49 })
  assert.deepEqual(nativeShortcut('Fn+Space', true), { code: 49, mask: 16, handsFree: 36 })
  assert.equal(shortcutFromNative(49, 16, true), 'Fn+Space')
})
