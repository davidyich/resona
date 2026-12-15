import { nativeTheme, type BrowserWindow } from 'electron'
import { release } from 'node:os'
import { nativeLibrary } from './native-library'

function loadMaterial() {
  return nativeLibrary('libresona_window.dylib').func(
    'void resona_material(uintptr_t handle, int slot, double x, double y, double w, double h, double radius, double opacity)',
  )
}
// Every dictation creates a fresh window. Keep one native binding for the
// process instead of loading another library handle for each window.
let material: ReturnType<typeof loadMaterial> | undefined

export function setupCompactMaterial(win: BrowserWindow) {
  // A full-window vibrancy effect also paints the transparent space reserved
  // for popovers. Clip effects to each recorder, picker and tooltip island.
  const contents = win.webContents
  let windowsMaterial = false
  contents.ipc.handle('compact-material', (event, rects: number[][]) => {
    if (win.isDestroyed() || event.senderFrame !== contents.mainFrame) return false
    if (
      !Array.isArray(rects) ||
      rects.length !== 16 ||
      rects.some(
        (rect) =>
          !Array.isArray(rect) ||
          rect.length !== 6 ||
          rect[5] > 1 ||
          rect.slice(2).some((n) => n < 0) ||
          rect.some((n) => !Number.isFinite(n) || Math.abs(n) > 2048),
      )
    )
      return false
    const zoom = contents.getZoomFactor()
    if (nativeTheme.prefersReducedTransparency) rects = rects.map(() => [0, 0, 0, 0, 0, 0])
    const enabled = rects.some((rect) => rect[2] > 0 && rect[3] > 0)
    if (process.platform === 'win32') {
      if (Number(release().split('.')[2]) < 22621) return false
      try {
        if (enabled) {
          win.setShape(rects.flatMap((rect) => roundedShape(rect.map((n) => n * zoom))))
          if (!windowsMaterial) win.setBackgroundMaterial('acrylic')
          windowsMaterial = true
        } else if (windowsMaterial) {
          win.setBackgroundMaterial('none')
          win.setShape([])
          windowsMaterial = false
        }
        return enabled
      } catch {
        // Restore the transparent canvas and opaque CSS islands if the OS or
        // Electron build cannot combine an acrylic backdrop with a shaped HWND.
        try {
          win.setBackgroundMaterial('none')
          win.setShape([])
        } catch {}
        windowsMaterial = false
        return false
      }
    }
    if (!material && !enabled) return false
    try {
      const paint = (material ??= loadMaterial())
      const handle = win.getNativeWindowHandle().readBigUInt64LE()
      rects.forEach(([x, y, width, height, radius, opacity], slot) =>
        paint(handle, slot, x * zoom, y * zoom, width * zoom, height * zoom, radius * zoom, opacity),
      )
      return rects.some((rect) => rect[2])
    } catch {
      // Older local builds can still use the higher-contrast CSS surface.
      return false
    }
  })
}

// setShape accepts rectangles rather than paths. Only the rounded ends need
// one-pixel strips; the centre remains a single rectangle (at most ~65 each).
function roundedShape([x, y, width, height, radius]: number[]) {
  if (width <= 0 || height <= 0) return []
  x = Math.round(x)
  y = Math.round(y)
  width = Math.round(width)
  height = Math.round(height)
  const r = Math.min(32, Math.max(0, Math.round(radius)), Math.floor(width / 2), Math.floor(height / 2))
  const rects = [{ x, y: y + r, width, height: height - 2 * r }].filter((rect) => rect.height > 0)
  for (let row = 0; row < r; row++) {
    const inset = Math.ceil(r - Math.sqrt(r * r - (r - row - 0.5) ** 2))
    const strip = { x: x + inset, y: y + row, width: width - 2 * inset, height: 1 }
    if (strip.width > 0) rects.push(strip, { ...strip, y: y + height - row - 1 })
  }
  return rects
}
