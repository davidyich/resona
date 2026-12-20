import { observeMaterialSurfaces } from './material-client'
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

window.addEventListener(
  'DOMContentLoaded',
  () => {
    document.documentElement.dataset.platform = process.platform
  },
  { once: true },
)

if (location.hash === '#mini')
  observeMaterialSurfaces(
    '.recorder.floating, .audio-sources:has(.audio-sources-content), .audio-sources .rs-popover, .rs-popover:popover-open, .hint-bubble:popover-open, .toast, dialog:modal',
  )
