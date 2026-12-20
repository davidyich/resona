// Run after npm run bundle: node --import tsx tests/object-editor.mjs
import { _electron as electron } from 'playwright'
import assert from 'node:assert/strict'
import { mkdtemp, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve, sep } from 'node:path'
import { Vault } from '../desktop/vault.ts'
import { entry } from '../desktop/domain.ts'
import manifest from '../package.json' with { type: 'json' }
import { libraryLocation } from '../desktop/library-location.ts'

const base = await realpath(tmpdir())
const profile = await mkdtemp(join(base, 'resona-object-editor-'))
const env = { ...process.env }
delete env.ELECTRON_RUN_AS_NODE
let app
try {
  const vault = await Vault.open(libraryLocation(profile), {
    isAsyncEncryptionAvailable: async () => false,
  })
  vault.settings({
    ...vault.prefs,
    onboarded: true,
    modelsReviewed: true,
    showObjects: true,
    uiLanguage: 'en',
    theme: 'light',
    listen: false,
  })
  const owner = { id: 'editor-owner', title: 'Owner', type: 'person', at: 0 }
  const target = { id: 'editor-target', title: 'Target', type: 'person', at: 0 }
  vault.put({
    ...entry('note', owner.title, 'synthetic'),
    status: 'ready',
    objectRecord: true,
    objects: [owner],
  })
  vault.put({ ...entry('meeting', 'Target source', 'synthetic'), status: 'ready', objects: [target] })
  await writeFile(
    join(profile, 'installation.json'),
    JSON.stringify({ language: 'en', appVersion: manifest.version }),
  )
  const launch = () =>
    electron.launch({ args: [resolve('.'), '--user-data-dir=' + profile], env, timeout: 15000 })
  app = await launch()
  assert.equal(await realpath(await app.evaluate(({ app }) => app.getPath('userData'))), profile)
  let page = await app.firstWindow()
  page.setDefaultTimeout(5000)
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  const openObjects = async (ru = false) => {
    await page.locator('main .toolbar').waitFor()
    const sidebar = page.getByRole('button', {
      name: ru ? 'Показать панель' : 'Show sidebar',
      exact: true,
    })
    if (await sidebar.isVisible()) await sidebar.click()
    await page
      .locator('aside')
      .getByRole('button', { name: ru ? 'Объекты' : 'Objects', exact: true })
      .click()
  }
  const inspect = async (title) => {
    await page.locator('.rd-objects-page .rd-occurrence').getByText(title, { exact: true }).click()
    const dialog = page.getByRole('dialog')
    await dialog.waitFor()
    return dialog
  }
  const objects = async () =>
    (await page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))).entries.flatMap(
      (e) => e.objects,
    )
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setSize(560, 670))
  await openObjects()
  let dialog = await inspect('Owner')
  const body = dialog.getByRole('textbox', { name: 'Description', exact: true })
  await body.fill('@')
  let picker = page.getByRole('combobox', { name: 'Find a recording or object' })
  await picker.waitFor()
  assert.equal(await page.getByRole('option', { name: /^Owner/ }).count(), 0)
  await picker.fill('Target')
  await page.getByRole('option', { name: 'Target Person', exact: true }).click()
  await dialog.getByRole('button', { name: 'Unlink Target', exact: true }).waitFor()
  await body.focus()
  await body.evaluate((el) => {
    for (const node of [el, el.parentElement]) {
      assertStyle(node)
    }
    function assertStyle(node) {
      const style = getComputedStyle(node)
      if (style.outlineStyle !== 'none' || style.boxShadow !== 'none') throw Error('Editor focus frame')
    }
  })
  await dialog.getByRole('button', { name: 'Save', exact: true }).click()
  await dialog.waitFor({ state: 'hidden' })
  assert.match(
    (await objects()).find((o) => o.id === owner.id).description,
    /\[@Target\]\(#resona-object-editor-target\)/,
  )
  dialog = await inspect('Target')
  await dialog.getByRole('button', { name: 'Unlink Owner', exact: true }).waitFor()
  const source = dialog.getByRole('button', { name: 'Source', exact: true })
  assert.equal(await source.evaluate((el) => el.lastElementChild?.tagName.toLowerCase()), 'svg')
  await dialog.getByRole('button', { name: 'Unlink Owner', exact: true }).click()
  await dialog.getByRole('button', { name: 'Save', exact: true }).click()
  await dialog.waitFor({ state: 'hidden' })
  assert.match((await objects()).find((o) => o.id === owner.id).description, /^Target(?:&#x20;|\s)*$/)
  dialog = await inspect('Owner')
  assert.equal(await dialog.getByRole('button', { name: 'Unlink Target', exact: true }).count(), 0)
  // Removing a manual relation and then mentioning the same target cancels the pending unlink.
  const relations = dialog.getByRole('combobox', { name: 'Find or create a related object' })
  await relations.fill('Target')
  await dialog.getByRole('option', { name: 'Target People', exact: true }).click()
  await dialog.getByRole('button', { name: 'Save', exact: true }).click()
  await dialog.waitFor({ state: 'hidden' })
  dialog = await inspect('Owner')
  await dialog.getByRole('button', { name: 'Unlink Target', exact: true }).click()
  await dialog.getByRole('textbox', { name: 'Description', exact: true }).fill('@')
  picker = page.getByRole('combobox', { name: 'Find a recording or object' })
  await picker.fill('Target')
  await page.getByRole('option', { name: 'Target Person', exact: true }).click()
  await dialog.getByRole('button', { name: 'Unlink Target', exact: true }).waitFor()
  await dialog.getByRole('button', { name: 'Save', exact: true }).click()
  await dialog.waitFor({ state: 'hidden' })
  assert.match(
    (await objects()).find((o) => o.id === owner.id).description,
    /#resona-object-editor-target/,
  )
  // Recording edits are staged. Reopening its object retains the pending unlink;
  // adding that relation again must cancel the pending operation before saving the recording.
  const sidebar = page.getByRole('button', { name: 'Show sidebar', exact: true })
  if (await sidebar.isVisible()) await sidebar.click()
  await page.getByRole('button', { name: 'All recordings', exact: true }).click()
  await page.getByText('Target source', { exact: true }).first().click()
  await page.locator('.rd-tabs').getByText('Objects', { exact: true }).click()
  const editTarget = async () => {
    await page.locator('.rd-topic-open').getByText('Target', { exact: true }).click()
    const modal = page.getByRole('dialog')
    await modal.waitFor()
    return modal
  }
  dialog = await editTarget()
  await dialog.getByRole('button', { name: 'Unlink Owner', exact: true }).click()
  await dialog.getByRole('button', { name: 'Save', exact: true }).click()
  await dialog.waitFor({ state: 'hidden' })
  await page.getByText('Unsaved changes', { exact: true }).waitFor()
  dialog = await editTarget()
  assert.equal(await dialog.getByRole('button', { name: 'Unlink Owner', exact: true }).count(), 0)
  await dialog.getByRole('combobox', { name: 'Find or create a related object' }).fill('Owner')
  await dialog.getByRole('option', { name: 'Owner People', exact: true }).click()
  await dialog.getByRole('button', { name: 'Save', exact: true }).click()
  await dialog.waitFor({ state: 'hidden' })
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await page.getByText('Unsaved changes', { exact: true }).waitFor({ state: 'hidden' })
  assert.match(
    (await objects()).find((o) => o.id === owner.id).description,
    /#resona-object-editor-target/,
  )
  assert.deepEqual((await objects()).find((o) => o.id === target.id).related, [owner.id])
  await openObjects()
  dialog = await inspect('Owner')
  await dialog.getByRole('button', { name: 'Unlink Target', exact: true }).click()
  await dialog.getByRole('button', { name: 'Save', exact: true }).click()
  await dialog.waitFor({ state: 'hidden' })
  dialog = await inspect('Owner')
  await dialog.getByRole('textbox', { name: 'Description', exact: true }).fill('x'.repeat(3001))
  assert.equal(await dialog.getByRole('button', { name: 'Save', exact: true }).isEnabled(), false)
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
  await page.evaluate(async () => {
    await window.resona.invoke({ op: 'uiLanguage', value: 'ru' })
    await window.resona.invoke({ op: 'settings', prefs: { theme: 'dark' } })
  })
  await app.close()
  app = await launch()
  page = await app.firstWindow()
  page.setDefaultTimeout(5000)
  page.on('pageerror', (error) => errors.push(error.message))
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setSize(560, 670))
  await openObjects(true)
  dialog = await inspect('Owner')
  assert.equal(
    (await dialog.getByRole('textbox', { name: 'Описание', exact: true }).innerText()).trim(),
    'Target',
  )
  assert.equal(
    await dialog.getByRole('button', { name: 'Убрать связь с Target', exact: true }).count(),
    0,
  )
  await dialog.getByRole('textbox', { name: 'Описание', exact: true }).fill('@')
  picker = page.getByRole('combobox', { name: 'Найти запись или объект' })
  await picker.waitFor()
  await picker.fill('Target')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  await dialog.locator('.note-reference-chip').waitFor()
  assert.equal(errors.length, 0, errors.join('\n'))
  console.log(
    'Object description @ picker, self exclusion, reverse unlink, plain text, length limit, source chevron and relaunch passed in EN/light and RU/dark at 560px',
  )
} finally {
  await app?.close()
  assert.ok(profile.startsWith(base + sep) && profile.startsWith(join(base, 'resona-object-editor-')))
  await rm(profile, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 })
}
