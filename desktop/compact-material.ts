import { nativeTheme, type BrowserWindow } from 'electron'
import { windowsMaterial } from './windows-material'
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
  const windows = process.platform === 'win32' ? windowsMaterial(win) : undefined
  if (!windows && process.platform !== 'darwin') return
  const contents = win.webContents
  contents.ipc.handle(
    'compact-material',
    (event, rects: number[][], glass: boolean, recorder: number) => {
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
      if (windows)
        return windows(rects, glass === true && !nativeTheme.prefersReducedTransparency, recorder)
      if (nativeTheme.prefersReducedTransparency) rects = rects.map(() => [0, 0, 0, 0, 0, 0])
      const enabled = rects.some((rect) => rect[2] > 0 && rect[3] > 0)
      if (!material && !enabled) return false
      try {
        const paint = (material ??= loadMaterial())
        const zoom = contents.getZoomFactor()
        const handle = win.getNativeWindowHandle().readBigUInt64LE()
        rects.forEach(([x, y, width, height, radius, opacity], slot) =>
          paint(handle, slot, x * zoom, y * zoom, width * zoom, height * zoom, radius * zoom, opacity),
        )
        return rects.some((rect) => rect[2])
      } catch {
        // Older local builds can still use the higher-contrast CSS surface.
        return false
      }
    },
  )
}
