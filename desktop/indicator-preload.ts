import { contextBridge, ipcRenderer } from 'electron'
import type { Indicator, OverlayCommand } from './dictation-overlay'

contextBridge.exposeInMainWorld('indicator', {
  subscribe: (listener: (value: Indicator) => void) => {
    ipcRenderer.on('indicator', (_, state) => listener(state))
  },
  control: (session: number, cmd: OverlayCommand) =>
    ipcRenderer.send('dictation-control', session, cmd),
})
