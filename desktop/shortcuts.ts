import { globalShortcut } from 'electron'
import type { Preferences } from './domain'

export type MeetingAction = 'start' | 'pause' | 'stop'
type MapKeys = Preferences['meetingKeys']
const actions: MeetingAction[] = ['start', 'pause', 'stop']
const empty = (): MapKeys => ({ start: '', pause: '', stop: '' })

export class MeetingKeys {
  private installed = empty()
  private editing = false
  private reserved = false
  constructor(private perform: (action: MeetingAction) => void) {}
  reserve(active: boolean) {
    this.reserved = active
    if (active) {
      this.editing = false
      this.unregister()
    }
  }
  unregister() {
    for (const key of Object.values(this.installed)) if (key) globalShortcut.unregister(key)
    this.installed = empty()
  }
  capture(active: boolean, prefs: Preferences) {
    this.editing = active
    this.apply(prefs)
  }
  apply(prefs: Preferences) {
    if (this.reserved) return
    const target =
      this.editing || !prefs.onboarded || !prefs.meetingsEnabled ? empty() : prefs.meetingKeys
    if (actions.every((action) => target[action] === this.installed[action])) return
    const keys = Object.values(target).filter(Boolean)
    if (keys.length !== new Set(keys).size) throw Error('Для каждого действия выберите своё сочетание')
    if (
      keys.some(
        (key) =>
          !/^(?:(?:Command|Control|Alt|Shift)\+){1,4}(?:[A-Z0-9]|Space|F[1-7]|F11|F12)$/.test(key),
      )
    )
      throw Error('Выберите сочетание с модификатором')
    const previous = this.installed
    this.unregister()
    try {
      for (const action of actions) {
        const key = target[action]
        if (!key) continue
        if (!globalShortcut.register(key, () => this.perform(action)))
          throw Error('Сочетание ' + key + ' занято или недоступно')
        this.installed[action] = key
      }
    } catch (error) {
      this.unregister()
      for (const action of actions) {
        const key = previous[action]
        if (key && globalShortcut.register(key, () => this.perform(action)))
          this.installed[action] = key
      }
      throw error
    }
  }
}
