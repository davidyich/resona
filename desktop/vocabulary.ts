export type VocabularyEntry = { term: string; aliases: string[] }

export const vocabularyLimits = {
  entries: 300,
  aliases: 20,
  length: 120,
}

const word = /[\p{L}\p{N}]/u
const lineBreak = /[\r\n\u2028\u2029]/
const fold = (text: string) => text.trim().replace(/\s+/gu, ' ').toLowerCase()

function validPhrase(value: unknown): value is string {
  return (
    typeof value === 'string' &&
    value.length <= vocabularyLimits.length &&
    word.test(value) &&
    !lineBreak.test(value)
  )
}

export function validateVocabulary(value: unknown): value is VocabularyEntry[] {
  if (!Array.isArray(value) || value.length > vocabularyLimits.entries) return false
  const aliases = new Set<string>()
  return Array.from(value).every((entry) => {
    if (
      !entry ||
      typeof entry !== 'object' ||
      !validPhrase(entry.term) ||
      !Array.isArray(entry.aliases) ||
      !entry.aliases.length ||
      entry.aliases.length > vocabularyLimits.aliases
    )
      return false
    return Array.from(entry.aliases).every((alias) => {
      if (!validPhrase(alias)) return false
      const key = fold(alias)
      if (aliases.has(key)) return false
      aliases.add(key)
      return true
    })
  })
}

const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

export function vocabularyReplacer(value: unknown): (text: string) => string {
  if (!validateVocabulary(value) || !value.length) return (text) => text

  const terms = new Map<string, string>()
  for (const { term, aliases } of value) {
    for (const alias of aliases) {
      terms.set(fold(alias), term.trim())
    }
  }

  const alternatives = [...terms.keys()]
    .sort((a, b) => b.length - a.length)
    .map((alias) => escape(alias).replace(/ /g, '[^\\S\\r\\n\\u2028\\u2029]+'))
  const token = '[\\p{L}\\p{M}\\p{N}\\p{Pc}]'
  const join = "['’\\p{Pd}]"
  const pattern = new RegExp(
    `(?<!${token})(?<!${token}${join})(?:${alternatives.join('|')})(?!${token}|${join}${token})`,
    'giu',
  )
  // One pass over source text keeps generated output from triggering another rule.
  return (text) => text.replace(pattern, (match) => terms.get(fold(match)) ?? match)
}

export function vocabularyModel(
  installed: readonly { id: string; installed: boolean }[],
  preferred: readonly string[],
  language: 'ru' | 'en',
) {
  const local = ['gigaam4', 'gigaam', 'parakeet', 'whisper'] as const
  const supported = language === 'ru' ? local : (['parakeet', 'whisper'] as const)
  for (const id of [...preferred, ...supported]) {
    const model = supported.find((candidate) => candidate === id)
    if (model && installed.some((item) => item.id === model && item.installed)) return model
  }
}
