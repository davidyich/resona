import { t } from './i18n'

export type KeysIssue = 'accessibility' | 'input' | 'failed'
export type KeyPrivacyPane = 'device' | 'privacy' | 'accessibility'

// Both native helpers return 2 for a deliberate refusal. Never treat a timeout,
// a missing executable or a partial response as grounds to reset a permission.
export function keyProbeIssue(
  output: string,
  exitCode: number | string | null | undefined,
): KeysIssue | undefined {
  const result = output.trim()
  if (exitCode === 0 && result === 'ready') return undefined
  if (exitCode === 2 && result === 'denied accessibility') return 'accessibility'
  if (exitCode === 2 && result === 'denied input') return 'input'
  return 'failed'
}

// The Privacy pane was renamed on macOS 27 and split again in 27.3.
export function keyPrivacyPane(version: string): KeyPrivacyPane {
  const [major, minor] = version.split('.').map(Number)
  if (major === 27 && minor < 3) return 'device'
  if (major >= 27) return 'privacy'
  return 'accessibility'
}

export function keyPrivacyLabel(pane?: KeyPrivacyPane) {
  if (pane === 'device')
    return t('Управление устройством и доступ к данным', 'Device Control and Data Access')
  if (pane === 'privacy') return t('Конфиденциальность и безопасность', 'Privacy & Security')
  return t('Универсальный доступ', 'Accessibility')
}
