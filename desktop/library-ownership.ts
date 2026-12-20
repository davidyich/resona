import { lstatSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'

// The regular app owns its Chromium profile lock before it looks for this
// marker. Test checks that lock on both sides of claiming write access.
// Keep the claim outside the user's library (and its sync/export inventory).
const marker = (profile: string) => join(profile, 'resona-test-writer')

function owner(path: string) {
  const stat = lstatSync(path, { throwIfNoEntry: false })
  if (!stat) return
  if (!stat.isFile() || stat.size > 24) throw Error('Invalid library owner')
  const pid = Number(readFileSync(path, 'utf8'))
  if (!Number.isSafeInteger(pid) || pid <= 0) throw Error('Invalid library owner')
  try {
    process.kill(pid, 0)
    return pid
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== 'ESRCH') return pid
  }
}

export function claimOriginal(profile: string, regularRunning: () => boolean) {
  if (regularRunning()) return
  const path = marker(profile)
  try {
    if (owner(path)) return
    // A previous test process may have crashed. There is only one Test
    // profile owner, and the regular instance never creates this marker.
    rmSync(path, { force: true })
    writeFileSync(path, String(process.pid), { flag: 'wx', mode: 0o600 })
  } catch {
    return
  }
  const release = () => {
    try {
      if (owner(path) === process.pid) rmSync(path, { force: true })
    } catch {
      /* A missing marker is harmless on quit. */
    }
  }
  if (regularRunning()) {
    release()
    return
  }
  return release
}

// The Test watcher responds to the regular profile lock, finishes pending
// writes, and restarts in preview. Avoid opening a half-written recording.
export async function waitForOriginal(profile: string) {
  const path = marker(profile)
  for (;;) {
    try {
      if (!owner(path)) return
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return
      throw error
    }
    await delay(100)
  }
}
