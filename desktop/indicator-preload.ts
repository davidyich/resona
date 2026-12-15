import type { CompactStatus } from './compact-progress'
import { observeMaterialSurfaces } from './material-client'
import { contextBridge, ipcRenderer } from 'electron'
import type { Indicator, OverlayCommand } from './dictation-overlay'

contextBridge.exposeInMainWorld('indicator', {
  subscribe: (listener: (value: Indicator | CompactStatus) => void) => {
    ipcRenderer.on('indicator', (_, state: Indicator | CompactStatus) => {
      const glass = String(!!state.glass)
      if (document.documentElement.dataset.glass !== glass)
        document.documentElement.dataset.glass = glass
      listener(state)
    })
  },
  cancel: (session: number) => ipcRenderer.send('cancel-job', session),
  control: (session: number, cmd: OverlayCommand) =>
    ipcRenderer.send('dictation-control', session, cmd),
})

observeMaterialSurfaces('#pill:not([hidden]), #progress:not([hidden])')
