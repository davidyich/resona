import type { Preferences } from './domain'

export const syncIntervals = [2, 5, 10, 1440] as const

// Measure from an actual attempt, including manual sync. A busy recorder does not
// consume the interval: the next tick can retry once the library is available.
export class SyncSchedule {
  #lastAttempt?: number
  started(now: number) {
    this.#lastAttempt = now
  }
  due(prefs: Pick<Preferences, 'autoSync' | 'syncMinutes' | 'repo'>, now: number) {
    return (
      prefs.autoSync &&
      !!prefs.repo &&
      (this.#lastAttempt === undefined || now >= this.#lastAttempt + prefs.syncMinutes * 60000)
    )
  }
}
