import type { BrowserWindow } from 'electron'
import { release } from 'node:os'
import { loadLibrary, nativeLibrary } from './native-library'

const RGN_OR = 2
const WM_DPICHANGED = 0x02e0

function bindings() {
  const user = loadLibrary('user32.dll')
  const gdi = loadLibrary('gdi32.dll')
  return {
    dpi: user.func('uint32_t __stdcall GetDpiForWindow(uintptr_t)'),
    bounds: user.func('int __stdcall GetWindowRect(uintptr_t, void *)'),
    origin: user.func('int __stdcall ClientToScreen(uintptr_t, void *)'),
    set: user.func('int __stdcall SetWindowRgn(uintptr_t, uintptr_t, int)'),
    get: user.func('int __stdcall GetWindowRgn(uintptr_t, uintptr_t)'),
    rect: gdi.func('uintptr_t __stdcall CreateRectRgn(int, int, int, int)'),
    round: gdi.func('uintptr_t __stdcall CreateRoundRectRgn(int, int, int, int, int, int)'),
    combine: gdi.func('int __stdcall CombineRgn(uintptr_t, uintptr_t, uintptr_t, int)'),
    equal: gdi.func('int __stdcall EqualRgn(uintptr_t, uintptr_t)'),
    free: gdi.func('int __stdcall DeleteObject(uintptr_t)'),
  }
}
let api: ReturnType<typeof bindings> | undefined

// Chromium's client coordinates are CSS pixels. A Win32 region starts at the
// outer HWND corner, in physical pixels, even on a mixed-DPI desktop.
function shape(win: BrowserWindow, rects: number[][], recorder?: number[]) {
  const native = (api ??= bindings())
  const hwnd = win.getNativeWindowHandle().readBigUInt64LE()
  const bounds = Buffer.alloc(16)
  const origin = Buffer.alloc(8)
  const scale = (native.dpi(hwnd) / 96) * win.webContents.getZoomFactor()
  if (!scale || !native.bounds(hwnd, bounds) || !native.origin(hwnd, origin)) return false
  const dx = origin.readInt32LE() - bounds.readInt32LE()
  const dy = origin.readInt32LE(4) - bounds.readInt32LE(4)
  const union = native.rect(0, 0, 0, 0)
  if (!union) return false
  let installed = false
  try {
    for (const surface of rects) {
      const [x, y, w, h, r] = surface
      // HRGNs are binary. Leave one physical pixel for Chromium's antialiased
      // edge. The compositor still uses the exact, unexpanded rounded bounds.
      const guard = surface === recorder ? 1 : 0
      const diameter = Math.round(Math.min(w, h, 2 * r) * scale) + 2 * guard
      const part = native.round(
        dx + Math.round(x * scale) - guard,
        dy + Math.round(y * scale) - guard,
        dx + Math.round((x + w) * scale) + 1 + guard,
        dy + Math.round((y + h) * scale) + 1 + guard,
        diameter,
        diameter,
      )
      if (!part) return false
      try {
        if (!native.combine(union, union, part, RGN_OR)) return false
      } finally {
        native.free(part)
      }
    }
    // SetWindowRgn takes ownership on success. Never clear the clip, including
    // when glass is turned off or the renderer has no visible controls yet.
    const current = native.rect(0, 0, 0, 0)
    if (!current) return false
    try {
      if (!(native.get(hwnd, current) && native.equal(current, union))) {
        if (!native.set(hwnd, union, 1)) return false
        installed = true
      }
    } finally {
      native.free(current)
    }
    return { scale }
  } finally {
    if (!installed) native.free(union)
  }
}

function loadBackdrop() {
  const dll = nativeLibrary('resona_window.dll')
  return {
    paint: dll.func('int resona_material(uintptr_t, const double *, int)'),
    release: dll.func('void resona_material_release(uintptr_t)'),
  }
}
let backdrop: ReturnType<typeof loadBackdrop> | undefined

export function windowsMaterial(win: BrowserWindow) {
  const supported = Number(release().split('.')[2]) >= 22000
  const hwnd = win.getNativeWindowHandle().readBigUInt64LE()
  let islands: number[][] = []
  let recorder: number[] | undefined
  let glass = false
  let painting = false
  let material = false
  function clear() {
    if (material) backdrop?.release(hwnd)
    material = false
  }
  function apply() {
    if (win.isDestroyed() || painting) return false
    painting = true
    try {
      const area = shape(win, islands, recorder)
      if (area && glass && supported && islands.length) {
        const brush = (backdrop ??= loadBackdrop())
        const rects = Float64Array.from(
          islands.flatMap(([x, y, w, h, r, opacity]) => [
            x * area.scale,
            y * area.scale,
            w * area.scale,
            h * area.scale,
            r * area.scale,
            opacity,
          ]),
        )
        if (brush.paint(hwnd, rects, islands.length)) {
          material = true
          return true
        }
      }
    } catch {
      // The alpha canvas is still safe if Windows composition isn't available.
    } finally {
      painting = false
    }
    clear()
    return false
  }
  // Start clipped before the first frame. Do not call setBackgroundMaterial
  // on this HWND: even resetting it can turn transparent margins opaque.
  apply()
  win.hookWindowMessage(WM_DPICHANGED, () => setImmediate(apply))
  win.on('resize', apply)
  win.on('show', apply)
  win.once('closed', clear)
  return (rects: number[][], enabled: boolean, recorderIndex: number) => {
    glass = enabled
    recorder = rects[recorderIndex]
    islands = rects.filter(([, , width, height, , opacity]) => width > 0 && height > 0 && opacity > 0)
    return apply()
  }
}
