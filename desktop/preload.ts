import { contextBridge, ipcRenderer, webUtils } from 'electron'
import { maxRecordingFileBytes, maxRecordingFiles, type Bridge, type AttachmentInput } from './domain'
function subscribe<T>(channel: string, cb: (value: T) => void) {
  const handler = (_: Electron.IpcRendererEvent, value: T) => cb(value)
  ipcRenderer.on(channel, handler)
  return () => {
    ipcRenderer.off(channel, handler)
  }
}
const bridge: Bridge = {
  attachFiles: async (id, files) => {
    if (
      !files.length ||
      files.length > maxRecordingFiles ||
      files.some((file) => file.size > maxRecordingFileBytes)
    )
      throw Error('Attachment limit exceeded')
    const inputs: AttachmentInput[] = []
    for (const file of files) {
      const path = webUtils.getPathForFile(file)
      // Screenshots pasted from the clipboard have no path on disk.
      inputs.push(
        path ? { path } : { name: file.name, bytes: new Uint8Array(await file.arrayBuffer()) },
      )
    }
    return ipcRenderer.invoke('resona', { op: 'attachFiles', id, files: inputs })
  },
  importDropped: (files, kind) =>
    ipcRenderer.invoke('resona', {
      op: 'dropFiles',
      kind,
      paths: files.map((file) => webUtils.getPathForFile(file)),
    }),
  invoke: (cmd) => {
    // Drop paths may only come from native File objects.
    if (cmd.op === 'dropFiles' || cmd.op === 'attachFiles')
      return Promise.reject(new Error('Use the native file bridge'))
    return ipcRenderer.invoke('resona', cmd)
  },
  onSupport: (cb) => subscribe('support', cb),
  onUpdates: (cb) => subscribe('updates', cb),
  onOpenAccess: (cb) => subscribe('openAccess', cb),
  onBoot: (cb) => subscribe('boot', cb),
  onState: (cb) => subscribe('state', cb),
  onProgress: (cb) => subscribe('progress', cb),
  onDownloads: (cb) => subscribe('downloads', cb),
  onLevel: (cb) => subscribe('level', cb),
}
contextBridge.exposeInMainWorld('resona', bridge)

if (process.platform === 'darwin' && location.hash === '#mini') {
  window.addEventListener('DOMContentLoaded', () => {
    const root = document.documentElement
    const reduce = matchMedia('(prefers-reduced-transparency: reduce)')
    let last = ''
    const update = () => {
      const rects = ['.recorder.floating', '.audio-sources:popover-open'].map((selector) => {
        const el = document.querySelector<HTMLElement>(selector)
        if (!el || reduce.matches || root.dataset.glass !== 'true') return [0, 0, 0, 0, 0]
        // offset geometry ignores the transient transform of an entering popover.
        const radius = Math.min(
          parseFloat(getComputedStyle(el).borderTopLeftRadius),
          el.offsetHeight / 2,
        )
        return [el.offsetLeft, el.offsetTop, el.offsetWidth, el.offsetHeight, radius]
      })
      const key = JSON.stringify(rects)
      if (last === key) return
      last = key
      void ipcRenderer.invoke('compact-material', rects).then((enabled) => {
        if (last === key) root.toggleAttribute('data-material', enabled)
      })
    }
    const resize = new ResizeObserver(update)
    const observe = () => {
      resize.disconnect()
      document
        .querySelectorAll('.recorder.floating, .audio-sources')
        .forEach((el) => resize.observe(el))
      update()
    }
    new MutationObserver(observe).observe(document.getElementById('root')!, { childList: true })
    new MutationObserver(update).observe(root, { attributeFilter: ['class', 'data-glass'] })
    document.addEventListener('toggle', observe, true)
    window.addEventListener('resize', update)
    reduce.addEventListener('change', update)
    observe()
  })
}
