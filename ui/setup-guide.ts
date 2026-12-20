import type { AccessState, Snapshot, Command } from '../desktop/domain'
import { recommendedDictation, speechModelLanguage } from '../speech/types'

export type GuideAction = (command: Command) => Promise<unknown>
export type AccessKind = 'mic' | 'keys' | 'system'
export type GuideStep = AccessKind | 'micAccess' | 'model' | 'meetingModel' | 'trial'
export type GuideGoal = 'dictation' | 'meeting' | 'access' | 'combined'
export type GuideLocation = { goal: GuideGoal; step: GuideStep; welcome?: boolean }

export function guideSteps(goal: GuideGoal, s: AccessState, includeMicPermission = s.mac): GuideStep[] {
  const steps: GuideStep[] = includeMicPermission ? ['micAccess', 'mic'] : ['mic']
  if (goal === 'meeting') return [...steps, 'system']
  if (!s.permissions.shortcutsReserved) steps.push('keys')
  if (goal === 'access') steps.push('system')
  else {
    if (goal === 'combined') steps.push('system')
    steps.push('model')
    if (goal === 'combined') steps.push('meetingModel')
    steps.push('trial')
  }
  return steps
}

export function dictationModel(s: Pick<Snapshot, 'models' | 'prefs'>) {
  const { dictation, dictationChosen } = s.prefs
  const installed = (id: string) => s.models.some((m) => m.id === id && m.installed)
  if (dictation !== 'gigaam' && (installed(dictation) || dictationChosen)) return dictation
  const recommended = recommendedDictation(speechModelLanguage(s.prefs))
  if (installed(recommended)) return recommended
  const alternative = recommended === 'gigaam4' ? 'parakeet' : 'gigaam4'
  return installed(alternative) ? alternative : recommended
}

export function hasAudioAccess(s: AccessState, source: 'mic' | 'system') {
  return !s.mac || s.permissions[source] === 'granted' || s.verified[source]
}

// Remember only the location of the guide. Never persist a permission decision
// or a sample phrase. Keep the two Resona Test workspaces independent.
function guideKey(original = false) {
  return original ? 'setupGuide.original' : 'setupGuide'
}
export function rememberGuide(location?: GuideLocation, original = false) {
  try {
    if (location) localStorage.setItem(guideKey(original), JSON.stringify(location))
    else localStorage.removeItem(guideKey(original))
  } catch {}
}
export function resumeGuide(s: Snapshot): GuideLocation | undefined {
  try {
    const value = JSON.parse(localStorage.getItem(guideKey(s.originalLibrary)) ?? 'null')
    if (!value || !['meeting', 'dictation', 'combined'].includes(value.goal)) return
    const steps = guideSteps(value.goal, s)
    let step = steps.includes(value.step) ? value.step : 'mic'
    if (value.goal !== 'meeting' && !hasAudioAccess(s, 'mic')) step = 'micAccess'
    if (
      step === 'trial' &&
      !s.models.some((model) => model.id === s.prefs.dictation && model.installed)
    )
      step = 'model'
    return { goal: value.goal, step, welcome: value.welcome === true }
  } catch {
    return
  }
}
