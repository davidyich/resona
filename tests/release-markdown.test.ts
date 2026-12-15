import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { test } from 'node:test'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { releaseNotes } from '../desktop/release-notes'
import { safeReleaseLink } from '../desktop/release-notes'
import { ReleaseMarkdown } from '../ui/release-markdown'

const render = (text: string) =>
  renderToStaticMarkup(
    createElement(ReleaseMarkdown, { text, openLink: () => assert.fail('No automatic navigation') }),
  )

test('release notes render lists, emphasis and installation links in both languages', async () => {
  for (const version of ['0.1.16', '0.1.17', '0.1.18', '0.1.19', '0.1.20', '0.1.21']) {
    const body = await readFile(new URL('../releases/v' + version + '.md', import.meta.url), 'utf8')
    for (const language of ['en', 'ru'] as const) {
      const html = render(releaseNotes(body, language))
      assert.match(html, /^<ul><li>/)
      assert.match(html, /<a href="https:\/\/github.com\/davidyich\/resona\//)
      assert.doesNotMatch(html, /\*\*|\]\(https:/)
      if (version !== '0.1.16') assert.match(html, /<strong>/)
    }
  }
})

test('only explicit HTTPS URLs inside the release repository are accepted', () => {
  const allowed = 'https://github.com/davidyich/resona/blob/v0.1.19/INSTALL.md#gatekeeper'
  assert.equal(safeReleaseLink(allowed), allowed)
  assert.equal(
    safeReleaseLink('https://github.com/davidyich/resona'),
    'https://github.com/davidyich/resona',
  )
  for (const url of [
    'javascript:alert(1)',
    'data:text/html,test',
    'file:///etc/passwd',
    '//github.com/davidyich/resona',
    'http://github.com/davidyich/resona',
    'https://github.com.evil.example/davidyich/resona',
    'https://user:password@github.com/davidyich/resona',
    'https://github.com:444/davidyich/resona',
    'https://github.com/davidyich/resona-evil',
    'https://github.com/davidyich/resona/../other',
    'https://github.com/davidyich/resona/%2e%2e/other',
    'https://github.com/davidyich/resona\n/README.md',
    'https://github.com/davidyich/resona\\README.md',
    'https://evil.example/track',
  ])
    assert.equal(safeReleaseLink(url), undefined, url)
})

test('remote content cannot create HTML, network embeds or unsafe links', () => {
  const html = render(
    [
      '<script>alert(1)</script><img src="https://evil.example/pixel" onerror="alert(1)">',
      '<iframe src="https://evil.example/embed"></iframe>',
      '',
      '![Tracking image](https://evil.example/pixel)',
      '',
      '[unsafe](javascript:alert) [remote](https://evil.example/track)',
      '',
      '```html',
      '<img src=x onerror=alert(1)> **literal**',
      '```',
    ].join('\n'),
  )
  assert.doesNotMatch(html, /<(?:script|img|iframe|a|link|style)\b/)
  assert.match(html, /&lt;script&gt;/)
  assert.match(html, /Tracking image/)
  assert.match(html, /<pre><code>&lt;img src=x onerror=alert\(1\)&gt; \*\*literal\*\*<\/code><\/pre>/)
})

test('basic Markdown preserves headings, ordered lists, code and paragraphs', () => {
  const html = render(
    '### Changes\n\n3. **First** item\n4. Second `code` item\n\nA paragraph with *emphasis*.',
  )
  assert.match(html, /<h3>Changes<\/h3>/)
  assert.match(
    html,
    /<ol start="3"><li><strong>First<\/strong> item<\/li><li>Second <code>code<\/code> item<\/li><\/ol>/,
  )
  assert.match(html, /<p>A paragraph with <em>emphasis<\/em>\.<\/p>/)
})
