import type { UiLanguage } from './i18n'

// Select before truncating: a long English section must not hide the Russian one.
// Keep this module free of Node APIs so a language change can update an open dialog.
export function releaseNotes(body: string, language: UiLanguage) {
  const sections = new Map<UiLanguage, string[]>()
  let selected: UiLanguage | undefined
  let fenced = false
  for (const line of body.replace(/\r\n?/g, '\n').split('\n')) {
    if (/^\s*(```|~~~)/.test(line)) fenced = !fenced
    const heading = !fenced && /^#{1,2}\s+(English|Русский|Russian)\s*#*\s*$/i.exec(line)
    if (heading) {
      selected = heading[1].toLowerCase() === 'english' ? 'en' : 'ru'
      if (!sections.has(selected)) sections.set(selected, [])
    } else if (selected) sections.get(selected)!.push(line)
  }
  // Older, single-language releases have no language headings. Preserve their notes.
  // A bilingual release missing this language gets no unrelated-language fallback.
  const text = sections.size ? (sections.get(language)?.join('\n') ?? '') : body
  return text
    .trim()
    .replace(/^#+ Resona [^\n]*\n*/i, '')
    .trim()
    .slice(0, 12000)
}

// Release notes are untrusted remote text. Only this repository may be opened,
// and only after an explicit click. Never render HTML, images or remote embeds.
export function safeReleaseLink(value: string) {
  if (typeof value !== 'string' || value.length > 4096 || /[\u0000-\u0020\u007f\\]/.test(value))
    return undefined
  try {
    const url = new URL(value)
    if (
      url.protocol !== 'https:' ||
      url.hostname !== 'github.com' ||
      url.port ||
      url.username ||
      url.password ||
      !/^\/davidyich\/resona(?:\/|$)/.test(url.pathname)
    )
      return undefined
    return url.href
  } catch {
    return undefined
  }
}
