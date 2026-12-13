// Physical key positions keep the shortcut usable across keyboard layouts.
const modifiers = { Control: 2, Alt: 1, Shift: 8, Meta: 4, Fn: 16 } as const
type Modifier = keyof typeof modifiers
const modifierNames = Object.keys(modifiers) as Modifier[]
const keys = {
  KeyA: [0, 0x1e],
  KeyB: [11, 0x30],
  KeyC: [8, 0x2e],
  KeyD: [2, 0x20],
  KeyE: [14, 0x12],
  KeyF: [3, 0x21],
  KeyG: [5, 0x22],
  KeyH: [4, 0x23],
  KeyI: [34, 0x17],
  KeyJ: [38, 0x24],
  KeyK: [40, 0x25],
  KeyL: [37, 0x26],
  KeyM: [46, 0x32],
  KeyN: [45, 0x31],
  KeyO: [31, 0x18],
  KeyP: [35, 0x19],
  KeyQ: [12, 0x10],
  KeyR: [15, 0x13],
  KeyS: [1, 0x1f],
  KeyT: [17, 0x14],
  KeyU: [32, 0x16],
  KeyV: [9, 0x2f],
  KeyW: [13, 0x11],
  KeyX: [7, 0x2d],
  KeyY: [16, 0x15],
  KeyZ: [6, 0x2c],
  Digit0: [29, 0x0b],
  Digit1: [18, 0x02],
  Digit2: [19, 0x03],
  Digit3: [20, 0x04],
  Digit4: [21, 0x05],
  Digit5: [23, 0x06],
  Digit6: [22, 0x07],
  Digit7: [26, 0x08],
  Digit8: [28, 0x09],
  Digit9: [25, 0x0a],
  F1: [122, 0x3b],
  F2: [120, 0x3c],
  F3: [99, 0x3d],
  F4: [118, 0x3e],
  F5: [96, 0x3f],
  F6: [97, 0x40],
  F7: [98, 0x41],
  F8: [100, 0x42],
  F9: [101, 0x43],
  F10: [109, 0x44],
  F11: [103, 0x57],
  F12: [111, 0x58],
  F13: [105, 0x64],
  F14: [107, 0x65],
  F15: [113, 0x66],
  F16: [106, 0x67],
  F17: [64, 0x68],
  F18: [79, 0x69],
  F19: [80, 0x6a],
  F20: [90, 0x6b],
  Fn: [63, null],
  Space: [49, 0x39],
  Enter: [36, 0x1c],
  Tab: [48, 0x0f],
  Escape: [53, 0x01],
  Backspace: [51, 0x0e],
  Delete: [117, 0x153],
  Insert: [114, 0x152],
  Home: [115, 0x147],
  End: [119, 0x14f],
  PageUp: [116, 0x149],
  PageDown: [121, 0x151],
  ArrowUp: [126, 0x148],
  ArrowDown: [125, 0x150],
  ArrowLeft: [123, 0x14b],
  ArrowRight: [124, 0x14d],
  Backquote: [50, 0x29],
  Minus: [27, 0x0c],
  Equal: [24, 0x0d],
  BracketLeft: [33, 0x1a],
  BracketRight: [30, 0x1b],
  Backslash: [42, 0x2b],
  IntlBackslash: [10, 0x56],
  Semicolon: [41, 0x27],
  Quote: [39, 0x28],
  Comma: [43, 0x33],
  Period: [47, 0x34],
  Slash: [44, 0x35],
  Numpad0: [82, 0x52],
  Numpad1: [83, 0x4f],
  Numpad2: [84, 0x50],
  Numpad3: [85, 0x51],
  Numpad4: [86, 0x4b],
  Numpad5: [87, 0x4c],
  Numpad6: [88, 0x4d],
  Numpad7: [89, 0x47],
  Numpad8: [91, 0x48],
  Numpad9: [92, 0x49],
  NumpadDecimal: [65, 0x53],
  NumpadMultiply: [67, 0x37],
  NumpadAdd: [69, 0x4e],
  NumpadDivide: [75, 0x135],
  NumpadEnter: [76, 0x11c],
  NumpadSubtract: [78, 0x4a],
  NumpadEqual: [81, null],
} as const
type Key = keyof typeof keys
const keyNames = Object.keys(keys) as Key[]
const isFunctionKey = (key: Key) => /^F\d+$/.test(key)
const typingKeys = new Set<Key>([
  ...keyNames.filter((key) => /^(Key|Digit|Numpad)/.test(key)),
  'Backquote',
  'Minus',
  'Equal',
  'BracketLeft',
  'BracketRight',
  'Backslash',
  'IntlBackslash',
  'Semicolon',
  'Quote',
  'Comma',
  'Period',
  'Slash',
])
const currentPlatform = () =>
  typeof process !== 'undefined'
    ? process.platform
    : navigator.platform.startsWith('Mac')
      ? 'darwin'
      : 'win32'

export const defaultDictationShortcut = (platform = currentPlatform()) =>
  platform === 'darwin' ? 'Fn' : 'Control+Meta'

export const defaultHandsFreeShortcut = (platform = currentPlatform()) =>
  platform === 'darwin' ? 'Fn+Space' : 'Alt+KeyD'

export function normalizeDictationShortcut(
  value: unknown,
  platform = currentPlatform(),
): string | undefined {
  // Normalize the legacy numeric format independently from default migration.
  if (value === 8) return platform === 'darwin' ? 'Fn' : 'F8'
  if (value === 9 || value === 10) return `F${value}`
  if (typeof value !== 'string' || value.length > 50) return
  if (value === 'Control+Meta' && platform !== 'darwin') return value
  const parts = value.split('+')
  const key = parts.pop() as Key
  if (!Object.hasOwn(keys, key) || keys[key][platform === 'darwin' ? 0 : 1] === null) return
  const ordered = modifierNames.filter((mod) => parts.includes(mod))
  if (parts.length !== ordered.length || (ordered.includes('Fn') && platform !== 'darwin')) return
  if (key === 'Fn' && ordered.length) return
  if (ordered.length === 1 && ordered[0] === 'Shift' && typingKeys.has(key)) return
  if (!ordered.length && key !== 'Fn' && !isFunctionKey(key)) return
  return [...ordered, key].join('+')
}

export const initialDictationShortcut = (
  value: unknown,
  platform = currentPlatform(),
  migrated = false,
) =>
  !migrated && platform !== 'darwin' && (value === 'Alt+KeyD' || value === 'F8' || value === 8)
    ? defaultDictationShortcut(platform)
    : (normalizeDictationShortcut(value, platform) ?? defaultDictationShortcut(platform))

export const initialHandsFreeShortcut = (
  value: unknown,
  hold: string,
  platform = currentPlatform(),
  meeting: string[] = [],
) => {
  const next = normalizeDictationShortcut(value, platform) ?? defaultHandsFreeShortcut(platform)
  const used = [hold, ...meeting].map(shortcutIdentity)
  return (
    [
      next,
      platform === 'darwin' ? 'Fn+Enter' : 'Control+Alt+KeyD',
      'Control+Shift+KeyD',
      'Control+Alt+Shift+KeyD',
    ].find((candidate) => !used.includes(shortcutIdentity(candidate))) ?? next
  )
}

export const dictationStartsHandsFree = (_mac: boolean, target?: number) => !target

const punctuation: Partial<Record<Key, string>> = {
  Backquote: '`',
  Minus: '-',
  Equal: '=',
  BracketLeft: '[',
  BracketRight: ']',
  Backslash: '\\',
  IntlBackslash: 'ISO \\',
  Semicolon: ';',
  Quote: "'",
  Comma: ',',
  Period: '.',
  Slash: '/',
  ArrowUp: '↑',
  ArrowDown: '↓',
  ArrowLeft: '←',
  ArrowRight: '→',
}
export function formatDictationShortcut(shortcut: string, mac: boolean): string {
  const labels = {
    Control: 'Ctrl',
    Alt: mac ? 'Option' : 'Alt',
    Shift: 'Shift',
    Meta: mac ? 'Cmd' : 'Win',
    Fn: 'Fn',
  }
  return shortcut
    .split('+')
    .map(
      (part) =>
        labels[part as Modifier] ??
        punctuation[part as Key] ??
        part.replace(/^(Key|Digit)/, '').replace(/^Numpad/, 'Num '),
    )
    .join(' + ')
}

export function shortcutFromKeyboardEvent(
  event: Pick<
    KeyboardEvent,
    'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey' | 'getModifierState'
  >,
  platform = currentPlatform(),
) {
  if (
    platform !== 'darwin' &&
    /^(Control|Meta)(Left|Right)$/.test(event.code) &&
    event.ctrlKey &&
    event.metaKey &&
    !event.altKey &&
    !event.shiftKey
  )
    return 'Control+Meta'
  const parts = [
    event.ctrlKey && 'Control',
    event.altKey && 'Alt',
    event.shiftKey && 'Shift',
    event.metaKey && 'Meta',
    event.code !== 'Fn' && event.getModifierState('Fn') && 'Fn',
    event.code,
  ]
  return normalizeDictationShortcut(parts.filter(Boolean).join('+'), platform)
}

export function nativeShortcut(shortcut: string, mac: boolean) {
  if (!mac && shortcut === 'Control+Meta') return { code: -1, mask: 6 }
  const parts = shortcut.split('+')
  const key = parts.pop() as Key
  return {
    code: keys[key][mac ? 0 : 1],
    mask: parts.reduce((mask, mod) => mask | modifiers[mod as Modifier], 0),
  }
}

export function shortcutFromNative(code: number, mask: number, mac: boolean) {
  if (!mac && code === -1 && mask === 6) return 'Control+Meta'
  const key = keyNames.find((key) => keys[key][mac ? 0 : 1] === code)
  if (!key) return
  const parts = modifierNames.filter((name) => mask & modifiers[name])
  return normalizeDictationShortcut([...parts, key].join('+'), mac ? 'darwin' : 'win32')
}

export function nativeCaptureKeys(mac: boolean) {
  const index = mac ? 0 : 1
  const available = keyNames.filter((key) => keys[key][index] !== null)
  return [
    available.map((key) => keys[key][index]).join(','),
    available
      .filter(isFunctionKey)
      .map((key) => keys[key][index])
      .join(','),
    available
      .filter((key) => typingKeys.has(key))
      .map((key) => keys[key][index])
      .join(','),
  ]
}

export const shortcutIdentity = (shortcut: string) =>
  shortcut
    .replace(/(Key|Digit)(?=[A-Z0-9]$)/, '')
    .replace('Meta', 'Command')
    .split('+')
    .sort()
    .join('+')

export const shortcutsCollide = (hold: string, handsFree: string, meeting: string[] = []) => {
  const keys = [hold, handsFree, ...meeting].filter(Boolean).map(shortcutIdentity)
  return new Set(keys).size !== keys.length
}
