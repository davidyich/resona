import type { BrowserWindow } from 'electron'
import { nativeLibrary } from './native-library'

function loadMaterial() {
  return nativeLibrary('libresona_window.dylib').func(
    'void resona_material(uintptr_t handle, int slot, double x, double y, double w, double h, double radius)',
  )
}

export function setupCompactMaterial(win: BrowserWindow) {
  // A full-window vibrancy effect also paints the transparent space reserved
  // for popovers. Clip separate effects to the recorder and audio picker.
  const contents = win.webContents
  let material: ReturnType<typeof loadMaterial> | undefined
  contents.ipc.handle('compact-material', (event, rects: number[][]) => {
    if (win.isDestroyed() || event.senderFrame !== contents.mainFrame) return false
    if (
      !Array.isArray(rects) ||
      rects.length !== 2 ||
      rects.some(
        (rect) =>
          !Array.isArray(rect) ||
          rect.length !== 5 ||
          rect.some((n) => !Number.isFinite(n) || Math.abs(n) > 2048),
      )
    )
      return false
    if (!material && !rects.some((rect) => rect[2])) return false
    try {
      const paint = (material ??= loadMaterial())
      const handle = win.getNativeWindowHandle().readBigUInt64LE()
      const zoom = contents.getZoomFactor()
      rects.forEach((rect, slot) => paint(handle, slot, ...rect.map((n) => n * zoom)))
      return rects.some((rect) => rect[2])
    } catch {
      // Older local builds can still use the higher-contrast CSS surface.
      return false
    }
  })
}
