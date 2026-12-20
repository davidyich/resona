import { watch, readlinkSync, type FSWatcher } from 'node:fs'
import { basename, dirname, join } from 'node:path'
import { loadLibrary } from './native-library'

// Probe the profile owner created by Electron's requestSingleInstanceLock.
// This also works with a release that predates the separate test channel,
// including when its last window is hidden in the tray.
export function regularInstanceProbe(profile: string): () => boolean {
  if (process.platform === 'win32') {
    // Chromium names a message-only window after the absolute user data path.
    const find = loadLibrary('user32.dll').func(
      'intptr_t __stdcall FindWindowExW(intptr_t, intptr_t, const char16_t *, const char16_t *)',
    )
    return () => !!find(-3, 0, 'Chrome_MessageWindow', profile)
  }
  const lock = join(profile, 'SingletonLock')
  return () => {
    try {
      const match = /-(\d+)$/.exec(readlinkSync(lock))
      if (!match || Number(match[1]) <= 0) return false
      process.kill(Number(match[1]), 0)
      return true
    } catch (error) {
      // A stale PID left by a crash does not own the shortcuts.
      return (error as NodeJS.ErrnoException).code === 'EPERM'
    }
  }
}

export function watchRegularInstance(
  profile: string,
  changed: (running: boolean) => void,
  probe = regularInstanceProbe(profile),
) {
  let watcher: FSWatcher | undefined
  let retry: NodeJS.Timeout | undefined
  let previous = false
  let stopped = false
  const lockName = process.platform === 'win32' ? 'lockfile' : 'SingletonLock'
  function closeWatcher() {
    watcher?.close()
    watcher = undefined
  }
  function refresh() {
    if (stopped) return
    const active = probe()
    if (previous !== active) {
      previous = active
      changed(active)
    }
    if (watcher) return
    // Watch only the directory entry, never library contents. On a first
    // install the regular profile may not have been created yet.
    const listen = (folder: string, name: string) => {
      watcher = watch(folder, { persistent: false }, (_event, file) => {
        if (file && file !== name && file !== basename(folder)) return
        if (folder !== profile || file === basename(folder)) closeWatcher()
        refresh()
        // The lock file can appear just before the Windows message window.
        clearTimeout(retry)
        retry = setTimeout(refresh, 40)
      })
      watcher.on('error', closeWatcher)
    }
    try {
      listen(profile, lockName)
    } catch {
      try {
        listen(dirname(profile), basename(profile))
      } catch {
        /* Retry on the next check. */
      }
    }
  }
  refresh()
  // Recover from dropped notifications, stale locks and directory moves.
  const timer = setInterval(refresh, 1000).unref()
  return () => {
    stopped = true
    clearInterval(timer)
    clearTimeout(retry)
    closeWatcher()
  }
}
