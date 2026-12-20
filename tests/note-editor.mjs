// Run after npm run bundle with: node --import tsx tests/note-editor.mjs
import { _electron as electron } from 'playwright'
import assert from 'node:assert/strict'
import { mkdir, mkdtemp, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve, sep } from 'node:path'
import { Vault } from '../desktop/vault.ts'
import { entry } from '../desktop/domain.ts'
import { RecordingDetails } from '../desktop/recording-details.ts'
import { libraryLocation } from '../desktop/library-location.ts'
import manifest from '../package.json' with { type: 'json' }

const base = await realpath(tmpdir())
const profile = await mkdtemp(join(base, 'resona-note-editor-'))
assert.ok(profile.startsWith(join(base, 'resona-note-editor-')))
const root = libraryLocation(profile)
const mod = process.platform === 'darwin' ? 'Meta' : 'Control'
const env = { ...process.env }
delete env.ELECTRON_RUN_AS_NODE
const fakeKeychain = { isAsyncEncryptionAvailable: async () => false }
const attachment = '\ufeff# Тест\r\n\r\n| Fruit | Count |\r\n| --- | ---: |\r\n| яблоко | 2 |\r\n'
const source =
  '## Original\n\n**Marked** and [@Fixture target](#resona-entry-TARGET). [Guide](https://example.test/guide) and [Local](file:///private.txt).\n\n| Fruit | Count |\n| --- | ---: |\n| apple | 1 |\n\nLast.'
let app
async function capture(page, name) {
  if (!process.env.RESONA_UI_ARTIFACTS) return
  await mkdir(process.env.RESONA_UI_ARTIFACTS, { recursive: true })
  await page.screenshot({ path: join(process.env.RESONA_UI_ARTIFACTS, name + '.png') })
}
try {
  const vault = await Vault.open(root, fakeKeychain)
  vault.settings({
    ...vault.prefs,
    onboarded: true,
    modelsReviewed: true,
    uiLanguage: 'en',
    theme: 'light',
    listen: false,
  })
  const target = vault.put({ ...entry('note', 'Fixture target', 'synthetic'), status: 'ready' })
  const project = { id: 'editor-project', type: 'project', title: 'Fixture project', at: 0 }
  vault.put({
    ...entry('meeting', 'Fixture meeting', 'synthetic'),
    status: 'ready',
    objects: [project],
  })
  for (let n = 0; n < 20; n++) {
    vault.put({ ...entry('dictation', 'Excluded dictation ' + n, 'synthetic'), status: 'ready' })
    vault.put({ ...entry('note', 'Extra note ' + n, 'synthetic'), status: 'ready' })
  }
  const item = vault.put({
    ...entry('note', 'Editor fixture', 'synthetic'),
    notes: source.replace('TARGET', target.id),
  })
  const details = new RecordingDetails(
    vault,
    item.id,
    () => {},
    (e) => {
      throw e
    },
    () => null,
  )
  await details.attach([{ name: 'editor-fixture.md', bytes: Buffer.from(attachment) }], 0)
  await details.finish()
  vault.update(item.id, { status: 'ready' })
  await writeFile(
    join(profile, 'installation.json'),
    JSON.stringify({ language: 'en', appVersion: manifest.version }),
  )

  const launch = () =>
    electron.launch({
      args: [resolve('.'), '--user-data-dir=' + profile, '--lang=en-US'],
      env,
      timeout: 15000,
    })
  app = await launch()
  const actualProfile = await app.evaluate(({ app }) => app.getPath('userData'))
  assert.equal(await realpath(actualProfile), profile)
  const page = await app.firstWindow()
  page.setDefaultTimeout(5000)
  page.on('pageerror', (error) => console.error('Renderer:', error.message))
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setSize(560, 670))
  const openNote = async (targetPage, ru = false) => {
    await targetPage.getByText('Editor fixture', { exact: true }).first().click()
    await targetPage
      .locator('.rd-tabs')
      .getByText(ru ? 'Заметка' : 'Note', { exact: true })
      .click()
  }
  await openNote(page)
  assert.equal(
    await page.getByRole('link', { name: 'Guide', exact: true }).getAttribute('href'),
    'https://example.test/guide',
  )
  assert.equal(await page.getByRole('link', { name: 'Local', exact: true }).count(), 0)
  await page.getByRole('button', { name: 'Edit note', exact: true }).click()
  const content = page.locator('.note-content')
  await content.locator('h2').getByText('Original').waitFor()
  await content.locator('strong').getByText('Marked').waitFor()
  await content.locator('th').getByText('Fruit').waitFor()
  assert.equal(await content.evaluate((el) => getComputedStyle(el).outlineStyle), 'none')
  console.log('Formatted note opens inside contenteditable in a 560 px light window')
  async function select(locator, start = 0, end = undefined) {
    await locator.evaluate(
      (el, [from, to]) => {
        const editable = el.closest('[contenteditable=true]')
        editable.focus()
        const text = document.createTreeWalker(el, NodeFilter.SHOW_TEXT).nextNode()
        const range = document.createRange()
        range.setStart(text, from)
        range.setEnd(text, to ?? text.length)
        const selection = getSelection()
        selection.removeAllRanges()
        selection.addRange(range)
      },
      [start, end],
    )
  }
  async function noEditorFrame(targetPage) {
    const editable = targetPage.locator('.note-content')
    await editable.evaluate((el) => el.focus())
    for (const selector of ['.note-content', '.note-visual', '.rd-note-editor']) {
      assert.deepEqual(
        await targetPage.locator(selector).evaluate((el) => {
          const style = getComputedStyle(el)
          return [style.outlineStyle, style.boxShadow]
        }),
        ['none', 'none'],
      )
    }
  }
  await noEditorFrame(page)
  await page.keyboard.press('Tab')
  assert.equal(
    await content
      .locator('.note-block-handle')
      .first()
      .evaluate((el) => document.activeElement === el),
    true,
  )
  assert.notEqual(
    await content
      .locator('.note-block-handle')
      .first()
      .evaluate((el) => getComputedStyle(el).backgroundColor),
    'rgba(0, 0, 0, 0)',
  )
  await page.keyboard.press('Shift+Tab')
  await noEditorFrame(page)
  assert.equal(await content.locator('.note-reference-chip svg').count(), 1)
  // Whole-block actions keep undo and the existing content intact.
  const actions = page.getByRole('menu', { name: 'Block actions' })
  await content.locator('.note-block-handle').first().click()
  await actions.getByRole('menuitem', { name: 'Duplicate block' }).click()
  assert.equal(await content.locator('h2').count(), 2)
  await page.keyboard.press(mod + '+z')
  assert.equal(await content.locator('h2').count(), 1)
  await content.locator('.note-block-handle').first().click()
  await actions.getByRole('menuitem', { name: 'Delete block' }).click()
  assert.equal(await content.locator('h2').count(), 0)
  await page.keyboard.press(mod + '+z')
  for (const location of ['above', 'below']) {
    const original = await content.innerText()
    await content.locator('.note-block-handle').first().click()
    await actions.getByRole('menuitem', { name: 'Insert block ' + location }).click()
    const choices = page.getByRole('group', { name: 'Insert block' })
    assert.equal(await choices.getByRole('button').count(), 8)
    assert.equal(
      await content.innerText(),
      original,
      'Opening the picker must not insert a slash or empty block',
    )
    assert.equal(
      await choices.locator('.note-context-items').evaluate((el) => el.scrollHeight > el.clientHeight),
      false,
    )
    await page
      .getByRole('group', { name: 'Insert block' })
      .getByRole('button', { name: 'Quote', exact: true })
      .click()
    assert.equal(
      await content
        .locator(
          location === 'above'
            ? 'blockquote + .note-block-handle + h2'
            : 'h2 + .note-block-handle + blockquote',
        )
        .count(),
      1,
    )
    await page.keyboard.press(mod + '+z')
    assert.equal(await content.innerText(), original, 'One undo restores the original block order')
  }
  await content.locator('.note-block-handle').first().click()
  await actions.getByRole('menuitem', { name: 'Insert block below' }).click()
  await page.keyboard.press('Escape')
  assert.equal(await content.locator('blockquote').count(), 0)
  // Search remains a combobox, includes objects and never includes dictations.
  await select(content.locator('p').getByText('Last.', { exact: true }), 0, 0)
  await page.keyboard.insertText('@')
  const picker = page.getByRole('combobox', { name: 'Find a recording or object' })
  await picker.waitFor()
  assert.equal(await page.getByRole('option', { name: /Excluded dictation/ }).count(), 0)
  assert.ok((await page.getByRole('option').count()) > 20)
  assert.equal(
    await page
      .locator('.note-reference-menu .note-context-items')
      .evaluate((el) => el.scrollHeight > el.clientHeight),
    true,
  )
  await picker.fill('Fixture')
  assert.equal(await page.getByRole('option').count(), 4)
  await capture(page, 'note-editor-light')
  await picker.fill('Fixture project')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  await content.locator('[data-note-href="#resona-object-editor-project"] svg').waitFor()
  await page.keyboard.press(mod + '+z')
  await picker.waitFor()
  await page.keyboard.press('Escape')
  // Replace the single @ left by the insertion history before the existing editing scenario.
  const paragraph = content.locator('p').getByText('Last.', { exact: true })
  if (!(await paragraph.count())) {
    await select(content.locator('p').filter({ hasText: /^@Last\.$/ }), 0, 1)
    await page.keyboard.press('Backspace')
  }
  console.log('Block actions, object chips, searchable scrolling picker and no editor frame passed')
  await select(content.locator('p').getByText('Last.', { exact: true }))
  await page.getByRole('button', { name: 'Heading 1', exact: true }).waitFor()
  await page.keyboard.press('F2')
  await page.getByRole('button', { name: 'Bold', exact: true }).evaluate((el) => {
    if (document.activeElement !== el || getComputedStyle(el).boxShadow === 'none')
      throw Error('Missing keyboard focus')
  })
  await page.getByRole('button', { name: 'Heading 1', exact: true }).click()
  await content.locator('h1').getByText('Last.').waitFor()
  for (const [label, tag] of [
    ['Bold', 'strong'],
    ['Italic', 'em'],
    ['Code', 'code'],
  ]) {
    await select(content.locator('h1'))
    await page.getByRole('button', { name: label, exact: true }).click()
    await content.locator('h1').locator(tag).getByText('Last.', { exact: true }).waitFor()
  }
  await select(content.locator('h1 code'), 0, 0)
  await page.keyboard.press('Alt+ArrowUp')
  assert.equal(await content.locator('h1 + .note-block-handle + .tableWrapper').count(), 1)
  await page.keyboard.press(mod + '+z')
  assert.equal(await content.locator('.tableWrapper + .note-block-handle + h1').count(), 1)
  await page.keyboard.press(mod + '+Shift+z')
  assert.equal(await content.locator('h1 + .note-block-handle + .tableWrapper').count(), 1)
  await content.getByText('apple', { exact: true }).click()
  await page.getByRole('button', { name: 'Add row below' }).click()
  await page.getByRole('button', { name: 'Add column to the right' }).click()
  assert.equal(await content.locator('tr').count(), 3)
  assert.equal(await content.locator('th').count(), 3)
  await content.locator('tr').nth(2).locator('td').first().click()
  await page.keyboard.insertText('груша')
  await page.keyboard.press('Tab')
  await page.keyboard.insertText('3')
  assert.equal(await content.locator('tr').nth(2).locator('td').nth(1).innerText(), '3')
  await content.locator('tr').nth(2).locator('td').nth(2).click()
  await page.getByRole('button', { name: 'Delete column' }).click()
  // Verify replacement via @ in a table cell.
  await content.locator('tr').nth(2).locator('td').nth(1).click()
  await page.keyboard.press('Home')
  await page.keyboard.insertText('@Fixture')
  await page.getByRole('option', { name: /Fixture target/ }).click()
  assert.equal(await content.locator('tr .note-edit-link').innerText(), '@Fixture target')
  // Reorder with the drag grip and verify the whole table moves.
  await content.locator('h1').evaluate((el) => el.scrollIntoView({ block: 'center' }))
  const handles = content.locator('.note-block-handle')
  await handles.nth(3).dragTo(content.locator('h2'))
  await content.locator('.note-block-handle + .tableWrapper').first().waitFor()
  assert.equal(await content.locator('.tableWrapper + .note-block-handle + h2').count(), 1)
  await page.keyboard.press(mod + '+z')
  assert.equal(await content.locator('h1 + .note-block-handle + .tableWrapper').count(), 1)
  await content.locator('h2').click()
  await page.keyboard.press('Home')
  await page.keyboard.press('Enter')
  await page.keyboard.press('ArrowUp')
  await page.keyboard.insertText('/')
  const slash = page.getByRole('group', { name: 'Insert block' })
  await slash.waitFor()
  assert.equal(
    await slash.locator('.note-context-items').evaluate((el) => getComputedStyle(el).scrollbarWidth),
    'none',
  )
  await page.keyboard.press('ArrowUp')
  await page.keyboard.press('Enter')
  assert.equal(await content.locator('table').count(), 2)
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await page.getByText('Unsaved changes').waitFor({ state: 'hidden' })
  console.log(
    'Selection, F2, drag, undo/redo, table actions, @ links and slash keyboard insertion passed',
  )

  await page
    .locator('.rd-tabs')
    .getByText(/Objects|Materials/)
    .first()
    .click()
  await page.locator('.rd-topic-open').getByText('editor-fixture.md').click()
  await page.getByRole('button', { name: 'Open', exact: true }).click()
  let modal = page.getByRole('dialog', { name: 'editor-fixture.md', exact: true })
  await modal.locator('h1').getByText('Тест').waitFor()
  await modal.getByText('яблоко').click()
  await page.keyboard.press('Home')
  await page.keyboard.insertText('зелёное ')
  await modal.getByRole('button', { name: 'Save', exact: true }).click()
  await modal.waitFor({ state: 'hidden' })
  const snapshot = () => page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
  const latest = (await snapshot()).entries.find((e) => e.id === item.id)
  assert.match(latest.notes, /груша/)
  const fileId = latest.objects.find((o) => o.file).file.id
  const saved = await page.evaluate(
    ({ id, fileId }) => window.resona.invoke({ op: 'readMarkdownAttachment', id, fileId }),
    { id: item.id, fileId },
  )
  assert.ok(saved.text.startsWith('\ufeff# Тест\r\n\r\n'))
  assert.match(saved.text, /зелёное яблоко/)
  assert.equal(saved.text.replaceAll('\r\n', '').includes('\n'), false)
  await page.evaluate(async () => {
    await window.resona.invoke({ op: 'uiLanguage', value: 'ru' })
    await window.resona.invoke({ op: 'settings', prefs: { theme: 'dark' } })
  })
  await app.close()
  app = await launch()
  const reopened = await app.firstWindow()
  reopened.setDefaultTimeout(5000)
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setSize(560, 670))
  await reopened.waitForFunction(() => document.documentElement.dataset.theme === 'dark')
  await openNote(reopened, true)
  await reopened.getByText('груша', { exact: true }).waitFor()
  await reopened.getByRole('button', { name: 'Редактировать заметку', exact: true }).click()
  await noEditorFrame(reopened)
  await reopened.locator('.note-block-handle').first().click()
  await reopened.getByRole('menu', { name: 'Действия с блоком' }).waitFor()
  await capture(reopened, 'note-editor-dark')
  await reopened.keyboard.press('Escape')
  await reopened.locator('.note-content th').getByText('Fruit', { exact: true }).waitFor()
  await reopened
    .locator('.rd-tabs')
    .getByText(/Объекты|Материалы/)
    .first()
    .click()
  await reopened.locator('.rd-topic-open').getByText('editor-fixture.md').click()
  await reopened.getByRole('button', { name: 'Открыть', exact: true }).click()
  modal = reopened.getByRole('dialog', { name: 'editor-fixture.md', exact: true })
  await modal.locator('td').getByText('зелёное яблоко').waitFor()
  console.log('Saved note and UTF-8 BOM/CRLF attachment reopened in dark Russian interface')
} catch (error) {
  if (app) {
    const page = await app.firstWindow()
    await capture(page, 'note-editor-failure')
  }
  throw error
} finally {
  await app?.close()
  assert.ok(profile.startsWith(base + sep))
  await rm(profile, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 })
}
