const { app, BrowserWindow, nativeTheme } = require('electron')
const { resolve } = require('node:path')
const koffi = require('koffi')
const assert = require('node:assert/strict')
const delay = require('node:timers/promises').setTimeout
app
  .whenReady()
  .then(async () => {
    const dll = koffi.load(resolve('native/bin/resona_window.dll'))
    const paint = dll.func('int resona_material(uintptr_t, const double *, int)')
    const release = dll.func('void resona_material_release(uintptr_t)')
    console.log('Windows composition', {
      version: process.getSystemVersion(),
      reduced: nativeTheme.prefersReducedTransparency,
    })
    const win = new BrowserWindow({
      width: 360,
      height: 320,
      frame: false,
      resizable: false,
      transparent: true,
      show: false,
      backgroundColor: '#00000000',
      hasShadow: false,
    })
    await win.loadURL('data:text/html,<body style="background:transparent"></body>')
    win.showInactive()
    const hwnd = win.getNativeWindowHandle().readBigUInt64LE()
    const small = Float64Array.of(9, 9, 342, 58, 22, 1)
    const large = Float64Array.of(9, 9, 342, 302, 22, 1)
    try {
      for (const rect of [small, large, small]) {
        const ok = paint(hwnd, rect, 1)
        console.log('rounded surface', rect[3], ok)
        assert.equal(ok, 1)
        await delay(100)
      }
    } finally {
      release(hwnd)
      win.destroy()
    }
    app.quit()
  })
  .catch((error) => {
    console.error(error)
    app.exit(1)
  })
