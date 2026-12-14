import { observeMaterialSurfaces } from './material-client'
import { contextBridge, ipcRenderer } from 'electron'
import type { Indicator, OverlayCommand } from './dictation-overlay'

contextBridge.exposeInMainWorld('indicator', {
  subscribe: (listener: (value: Indicator) => void) => {
    ipcRenderer.on('indicator', (_, state: Indicator) => {
      const glass = String(!!state.glass)
      if (document.documentElement.dataset.glass !== glass)
        document.documentElement.dataset.glass = glass
      listener(state)
    })
  },
  control: (session: number, cmd: OverlayCommand) =>
    ipcRenderer.send('dictation-control', session, cmd),
})

observeMaterialSurfaces('#pill:not([hidden])')
