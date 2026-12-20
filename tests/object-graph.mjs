// Run after npm run bundle: node --import tsx tests/object-graph.mjs
import { _electron as electron } from 'playwright'
import assert from 'node:assert/strict'
import { mkdir, mkdtemp, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve, sep } from 'node:path'
import { Vault } from '../desktop/vault.ts'
import { entry } from '../desktop/domain.ts'
import { libraryLocation } from '../desktop/library-location.ts'
import manifest from '../package.json' with { type: 'json' }

const base = await realpath(tmpdir())
const profile = await mkdtemp(join(base, 'resona-graph-'))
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
    uiLanguage: 'en',
    theme: 'light',
    listen: false,
    showObjects: true,
  })
  const fixture = ['Ada', 'Launch', 'Follow up', 'Research'].map((title, index) =>
    vault.put({
      ...entry('note', title, 'synthetic'),
      status: 'ready',
      objectRecord: true,
      objects: [
        {
          id: 'graph-' + index,
          type: ['person', 'project', 'task', 'term'][index],
          title,
          at: 0,
          origin: 'analysis',
        },
      ],
    }),
  )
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
  const openGraph = async (target, ru = false) => {
    const sidebar = target.getByRole('button', {
      name: ru ? 'Показать панель' : 'Show sidebar',
      exact: true,
    })
    await target.locator('main .toolbar').waitFor()
    if (await sidebar.isVisible()) await sidebar.click()
    await target.getByRole('button', { name: ru ? 'Объекты' : 'Objects', exact: true }).click()
    await target.getByRole('button', { name: ru ? 'Граф' : 'Graph', exact: true }).click()
    await target.locator('.object-graph-card').nth(3).waitFor()
  }
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setSize(1100, 780))
  await openGraph(page)
  assert.equal(
    await page.locator('.object-graph-tools').evaluate((el) => getComputedStyle(el).backgroundColor),
    await page.locator('.library-input').evaluate((el) => getComputedStyle(el).backgroundColor),
  )
  assert.equal(
    await page
      .getByRole('button', { name: 'Graph', exact: true })
      .evaluate((el) => getComputedStyle(el).backdropFilter),
    'none',
  )
  const node = (title) => page.locator('.object-graph-node').filter({ hasText: title })
  const handle = (title) => page.getByRole('button', { name: 'Link: ' + title, exact: true })
  const snapshot = () => page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
  const links = async () =>
    (await snapshot()).entries
      .filter((e) => fixture.some((f) => f.id === e.id))
      .flatMap((e) => e.objects.flatMap((o) => (o.related ?? []).map((id) => [o.id, id])))
  await page.getByRole('button', { name: 'Graph appearance', exact: true }).click()
  const panel = page.getByRole('dialog', { name: 'Graph appearance' })
  await panel.getByRole('switch', { name: 'Live physics' }).click()
  await panel.getByRole('combobox', { name: 'Link distance' }).click()
  await page.getByRole('option', { name: 'Long', exact: true }).click()
  await panel.getByRole('switch', { name: 'Grid', exact: true }).click()
  assert.equal(await page.locator('.object-graph-viewport').getAttribute('data-grid'), 'false')
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: 'Fit graph', exact: true }).click()
  await node('Ada').hover()
  await handle('Ada').hover()
  const checkPlus = async () =>
    assert.equal(
      await handle('Ada')
        .locator('svg')
        .evaluate((el) => getComputedStyle(el).stroke),
      'rgb(255, 255, 255)',
    )
  await checkPlus()
  const from = await handle('Ada').boundingBox(),
    to = await node('Launch').boundingBox()
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2)
  await page.mouse.down()
  await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2, { steps: 12 })
  await page.locator('.graph-link-preview').waitFor()
  assert.equal(await node('Launch').locator('..').getAttribute('data-link-target'), 'new')
  await checkPlus()
  const checkArc = async () => {
    const shape = await page.locator('.graph-link-preview').evaluate((path) => {
      const length = path.getTotalLength()
      const a = path.getPointAtLength(0)
      const b = path.getPointAtLength(length)
      return { length, chord: Math.hypot(b.x - a.x, b.y - a.y) }
    })
    assert.ok(shape.chord > 0 && shape.length < shape.chord * 1.04, JSON.stringify(shape))
  }
  await checkArc()
  if (process.env.RESONA_UI_ARTIFACTS) {
    await mkdir(process.env.RESONA_UI_ARTIFACTS, { recursive: true })
    await node('Launch').evaluate((el) => Promise.allSettled(el.getAnimations().map((a) => a.finished)))
    await page.screenshot({ path: join(process.env.RESONA_UI_ARTIFACTS, 'graph-link.png') })
  }
  await page.mouse.up()
  await page.waitForFunction(() => document.querySelectorAll('.object-graph-edges line').length === 1)
  assert.deepEqual(await links(), [['graph-0', 'graph-1']])
  const settled = await node('Launch').boundingBox()
  assert.ok(
    Math.abs(settled.x - to.x) < 1 && Math.abs(settled.y - to.y) < 1,
    'Linking keeps card positions',
  )
  assert.equal(
    (await snapshot()).entries.find((e) => e.id === fixture[0].id).objects[0].origin,
    'manual',
  )
  await node('Launch').hover()
  const reverse = await handle('Launch').boundingBox()
  const ada = await node('Ada').boundingBox()
  await page.mouse.move(reverse.x + reverse.width / 2, reverse.y + reverse.height / 2)
  await page.mouse.down()
  await page.mouse.move(ada.x + ada.width / 2, ada.y + ada.height / 2, { steps: 12 })
  await page.locator('.graph-link-status').filter({ hasText: 'Objects are already linked' }).waitFor()
  assert.equal(await node('Ada').locator('..').getAttribute('data-link-target'), 'linked')
  await checkArc()
  await page.keyboard.press('Escape')
  await page.mouse.up()
  assert.equal((await links()).length, 1)
  // Keyboard linking has the same save path. A reverse edge must not create a duplicate.
  await handle('Launch').focus()
  await page.keyboard.press('Enter')
  await node('Ada').focus()
  await page.keyboard.press('Enter')
  await page.getByText('Objects are already linked', { exact: true }).waitFor()
  assert.equal((await links()).length, 1)
  await handle('Ada').focus()
  await page.keyboard.press('Enter')
  await node('Ada').focus()
  await page.keyboard.press('Enter')
  assert.equal((await links()).length, 1)
  await node('Follow up').focus()
  await page.keyboard.press('Enter')
  await page.waitForFunction(() => document.querySelectorAll('.object-graph-edges line').length === 2)
  assert.equal((await links()).length, 2)
  await handle('Research').focus()
  await page.keyboard.press('Enter')
  await page.keyboard.press('Escape')
  assert.equal(await page.locator('.graph-link-status').count(), 0)
  console.log('Pointer/keyboard links, reverse duplicate, self-link and Escape guards passed')
  const edge = page.getByRole('button', { name: /Ada.*Follow up|Follow up.*Ada/ })
  const midpoint = await edge.evaluate((path) => {
    const point = path.getPointAtLength(path.getTotalLength() / 2)
    const screen = new DOMPoint(point.x, point.y).matrixTransform(path.getScreenCTM())
    return { x: screen.x, y: screen.y }
  })
  await page.mouse.click(midpoint.x, midpoint.y)
  assert.equal(await edge.getAttribute('aria-pressed'), 'true')
  await page.keyboard.press('Delete')
  await page.waitForFunction(() => document.querySelectorAll('.graph-edge-hit').length === 1)
  assert.deepEqual(await links(), [['graph-0', 'graph-1']])
  console.log('Edge pointer selection and Delete removed the persisted relation')
  const space = await page.locator('.object-graph-viewport').evaluate((el) => {
    const bounds = el.getBoundingClientRect()
    for (let y = bounds.top + 190; y < bounds.bottom - 160; y += 40)
      for (let x = bounds.left + 110; x < bounds.right - 110; x += 40)
        if (
          document.elementFromPoint(x, y) === el &&
          [...el.querySelectorAll('.object-graph-card')].every((card) => {
            const b = card.getBoundingClientRect()
            return x < b.left - 90 || x > b.right + 90 || y < b.top - 55 || y > b.bottom + 55
          })
        )
          return { x, y }
    throw Error('Expected space on graph')
  })
  const dragTo = async (target) => {
    await node('Ada').hover()
    await handle('Ada').hover()
    await page.mouse.down()
    await page.mouse.move(target.x, target.y, { steps: 14 })
  }
  const toolbar = await page.locator('.type-settings').boundingBox()
  await dragTo({ x: toolbar.x + 15, y: toolbar.y + 15 })
  await page.mouse.up()
  assert.equal(await page.getByRole('dialog').count(), 0)
  await dragTo(space)
  await page.keyboard.press('Escape')
  await page.mouse.up()
  assert.equal(await page.getByRole('dialog').count(), 0)
  const drop = async () => {
    await dragTo(space)
    await page.getByText('Release to create an object', { exact: true }).waitFor()
    await checkArc()
    await page.mouse.up()
    const dialog = page.getByRole('dialog')
    await dialog.getByRole('button', { name: 'Unlink Ada', exact: true }).waitFor()
    return dialog
  }
  const cancelled = await drop()
  await cancelled.getByRole('combobox', { name: 'Object type', exact: true }).click()
  await page.getByRole('option', { name: 'Task', exact: true }).click()
  await cancelled.getByRole('combobox', { name: 'Object type', exact: true }).click()
  await page.getByRole('option', { name: 'Person', exact: true }).click()
  await cancelled.getByRole('button', { name: 'Unlink Ada', exact: true }).waitFor()
  await cancelled.getByRole('button', { name: 'Cancel', exact: true }).click()
  await cancelled.waitFor({ state: 'hidden' })
  assert.equal(await page.locator('.object-graph-card').count(), 4)
  assert.equal(await page.locator('.graph-edge-hit').count(), 1)
  const draft = await drop()
  await draft.getByLabel('Title', { exact: true }).fill('Orbit')
  await draft.getByRole('combobox', { name: 'Object type', exact: true }).click()
  await page.getByRole('option', { name: 'New type…' }).click()
  await draft.getByLabel('Type name', { exact: true }).fill('Venue')
  await draft.getByLabel('Type description', { exact: true }).fill('Places to meet')
  if (process.env.RESONA_UI_ARTIFACTS)
    await page.screenshot({ path: join(process.env.RESONA_UI_ARTIFACTS, 'graph-draft.png') })
  await draft.getByRole('button', { name: 'Add', exact: true }).click()
  await node('Orbit').waitFor()
  const placed = await node('Orbit').boundingBox()
  assert.ok(
    Math.abs(placed.x + placed.width / 2 - space.x) < 2 &&
      Math.abs(placed.y + placed.height / 2 - space.y) < 2,
    JSON.stringify({ placed, space }),
  )
  const saved = (await snapshot()).entries.flatMap((e) => e.objects).find((o) => o.title === 'Orbit')
  assert.equal(saved.customType, 'Venue')
  assert.deepEqual(saved.related, ['graph-0'])
  console.log('Cancelled draft and new linked custom object at the drop point passed')
  await page.screenshot({ path: join(profile, 'graph-light-en.png') })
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
  await openGraph(page, true)
  assert.equal(await page.locator('.object-graph-viewport').getAttribute('data-grid'), 'false')
  await page.getByRole('button', { name: /Ada.*Orbit|Orbit.*Ada/ }).waitFor()
  await page.waitForFunction(() => document.querySelectorAll('.object-graph-edges line').length === 2)
  assert.equal((await links()).length, 1)
  await page.getByRole('button', { name: 'Вид графа', exact: true }).click()
  assert.equal(
    await page.getByRole('switch', { name: 'Физика связей', exact: true }).getAttribute('aria-checked'),
    'false',
  )
  assert.match(
    await page.getByRole('combobox', { name: 'Длина связей', exact: true }).textContent(),
    /Длинные/,
  )
  const bounds = await page.getByRole('dialog', { name: 'Вид графа' }).boundingBox()
  assert.ok(bounds.x >= 0 && bounds.y >= 0 && bounds.x + bounds.width <= 560)
  await page.screenshot({ path: join(profile, 'graph-dark-ru.png') })
  await page.keyboard.press('Escape')
  await node('Launch').click()
  const inspector = page.getByRole('dialog')
  await inspector.waitFor()
  await inspector.getByRole('button', { name: 'Удалить объект', exact: true }).click()
  await page.getByRole('alertdialog').getByRole('button', { name: 'Удалить', exact: true }).click()
  await page.waitForFunction(() => document.querySelectorAll('.object-graph-card').length === 4)
  assert.equal(await page.locator('.object-graph-edges line').count(), 1)
  assert.equal(errors.length, 0, errors.join('\n'))
  console.log('Links persisted after relaunch; inspector, dark Russian 560px controls passed')
  if (process.env.RESONA_GRAPH_KEEP_EVIDENCE) console.log('Evidence profile:', profile)
} finally {
  await app?.close()
  assert.ok(profile.startsWith(join(base, 'resona-graph-')) && profile.startsWith(base + sep))
  if (!process.env.RESONA_GRAPH_KEEP_EVIDENCE)
    await rm(profile, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 })
}
