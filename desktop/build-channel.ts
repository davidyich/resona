import { app } from 'electron'

// The channel travels in the installed package, independent of the shell that launches it.
export const testBuild =
  !app.isPackaged || app.getName() === 'Resona Test' || app.getVersion().includes('-')
export const productName = testBuild ? 'Resona Test' : 'Resona'
// Explorer caches group icons by AppUserModelID. Electron development
// windows must never seed the installed Test application's group.
function applicationId() {
  if (!testBuild) return 'run.devos.resona'
  if (process.platform !== 'win32') return 'run.devos.resona.test'
  return app.isPackaged ? 'run.devos.resona.test.app' : 'run.devos.resona.test.dev'
}
export const appId = applicationId()
