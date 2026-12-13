import { contextBridge, ipcRenderer, webUtils } from 'electron'
import type { Bridge } from './domain'
function subscribe<T>(channel: string, cb: (value: T) => void) {
  const handler = (_: Electron.IpcRendererEvent, value: T) => cb(value)
  ipcRenderer.on(channel, handler)
  return () => {
    ipcRenderer.off(channel, handler)
  }
}
const bridge: Bridge = {
  importDropped: (files, kind) =>
    ipcRenderer.invoke('resona', {
      op: 'dropFiles',
      kind,
      paths: files.map((file) => webUtils.getPathForFile(file)),
    }),
  invoke: (cmd) => {
    // Drop paths may only come from native File objects via importDropped.
    if (cmd.op === 'dropFiles') return Promise.reject(new Error('Use importDropped'))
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
