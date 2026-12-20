// Run after npm run bundle: node --import tsx tests/recipe-settings.mjs
import { _electron as electron } from 'playwright'
import assert from 'node:assert/strict'
import { mkdtemp, realpath, rm, writeFile, mkdir } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve, sep } from 'node:path'
import { Vault } from '../desktop/vault.ts'
import { entry } from '../desktop/domain.ts'
import { libraryLocation } from '../desktop/library-location.ts'
import manifest from '../package.json' with { type: 'json' }

const base = await realpath(tmpdir())
const profile = await mkdtemp(join(base, 'resona-recipe-ui-'))
assert.ok(profile.startsWith(join(base, 'resona-recipe-ui-')))
const root = libraryLocation(profile)
const keychain = { isAsyncEncryptionAvailable: async () => false }
const env = { ...process.env }
delete env.ELECTRON_RUN_AS_NODE
let app
async function capture(page, name) {
  if (!process.env.RESONA_UI_ARTIFACTS) return
  await mkdir(process.env.RESONA_UI_ARTIFACTS, { recursive: true })
  await page.screenshot({ path: join(process.env.RESONA_UI_ARTIFACTS, name + '.png') })
}
try {
  const vault = await Vault.open(root, keychain)
  vault.settings({
    ...vault.prefs,
    onboarded: true,
    modelsReviewed: true,
    uiLanguage: 'en',
    theme: 'light',
    listen: false,
    assistantEnabled: true,
    assistantProvider: 'openai',
    assistantModel: 'fixture',
    keys: { ...vault.prefs.keys, openai: 'synthetic-no-network-key' },
  })
  const source = vault.put({
    ...entry('meeting', 'Recipe source', 'synthetic'),
    status: 'ready',
    notes: 'Launch reviewed.',
    objects: [
      { id: 'fixture-category', type: 'custom', customType: 'Category', title: 'Release', at: 0 },
    ],
  })
  await writeFile(
    join(profile, 'installation.json'),
    JSON.stringify({ language: 'en', appVersion: manifest.version }),
  )
  const launch = async () => {
    const instance = await electron.launch({
      args: [resolve('.'), '--user-data-dir=' + profile, '--lang=en-US'],
      env,
      timeout: 15000,
    })
    assert.equal(await realpath(await instance.evaluate(({ app }) => app.getPath('userData'))), profile)
    await instance.evaluate(() => {
      globalThis.recipeRequest = Promise.withResolvers()
      globalThis.recipeResponse = Promise.withResolvers()
      globalThis.recipeFail = false
      globalThis.fetch = async (url) => {
        if (!String(url).endsWith('/chat/completions'))
          throw Error('Network disabled for recipe UI test')
        globalThis.recipeRequest.resolve()
        await globalThis.recipeResponse.promise
        return globalThis.recipeFail
          ? new Response('', { status: 401 })
          : Response.json({
              choices: [{ message: { content: '# Recipe result\n\nLaunch reviewed.' } }],
            })
      }
    })
    return instance
  }
  app = await launch()
  let page = await app.firstWindow()
  page.setDefaultTimeout(7000)
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  const settings = async (ru = false) => {
    await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setSize(1000, 740))
    await page.getByRole('button', { name: ru ? 'Настройки' : 'Settings', exact: true }).click()
    await page
      .locator('.settings .tabs')
      .getByRole('button', { name: ru ? 'Анализ' : 'Analysis', exact: true })
      .click()
    await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setSize(560, 670))
    await page.locator('.recipe-settings').scrollIntoViewIfNeeded()
  }
  const choose = async (label, option) => {
    const combo = page.getByRole('combobox', { name: label, exact: true })
    await combo.click()
    await page.getByRole('option', { name: option, exact: true }).click()
  }
  const snapshot = () => page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
  await settings()
  await page.getByRole('button', { name: 'Add recipe', exact: true }).click()
  const card = page.getByRole('dialog', { name: 'New recipe', exact: true })
  await card.getByRole('button', { name: 'Cancel', exact: true }).click()
  assert.equal(await page.locator('.recipe-card').count(), 0)
  assert.equal(await page.locator('.settings > .save').count(), 0)
  await page.getByRole('button', { name: 'Add recipe', exact: true }).click()
  await card.getByRole('textbox', { name: 'Name', exact: true }).fill('Launch review')
  await card
    .getByRole('textbox', { name: 'Instruction', exact: true })
    .fill('Review the selected category and link sources.')
  await card.getByRole('button', { name: 'Meetings', exact: true }).click()
  await card.getByRole('button', { name: 'Notes', exact: true }).click()
  await card.getByRole('button', { name: 'Tasks', exact: true }).click()
  await card.getByRole('alert').filter({ hasText: 'Choose at least one data type.' }).waitFor()
  assert.equal(await card.getByRole('button', { name: 'Done', exact: true }).isDisabled(), true)
  await card.getByRole('button', { name: 'Category', exact: true }).click()
  await card.getByRole('button', { name: 'Meetings', exact: true }).hover()
  await page.waitForFunction(() => {
    const selected = document.querySelector('.recipe-types [aria-pressed=true]')
    const other = document.querySelector('.recipe-types [aria-pressed=false]')
    return (
      selected &&
      other &&
      getComputedStyle(selected).backgroundColor !== getComputedStyle(other).backgroundColor
    )
  })
  assert.notEqual(
    await card
      .getByRole('button', { name: 'Category', exact: true })
      .evaluate((el) => getComputedStyle(el).backgroundColor),
    await card
      .getByRole('button', { name: 'Meetings', exact: true })
      .evaluate((el) => getComputedStyle(el).backgroundColor),
  )
  await card.getByRole('textbox', { name: 'Number of days', exact: true }).fill('0')
  await card.getByRole('alert').filter({ hasText: 'Choose between 1 and 366 days.' }).waitFor()
  await card.getByRole('textbox', { name: 'Number of days', exact: true }).fill('14')
  await choose('Repeat', 'Weekly')
  await card.getByRole('textbox', { name: 'Local time', exact: true }).fill('23:59')
  await card.getByRole('textbox', { name: 'Local time', exact: true }).fill('99:99')
  await choose('Repeat', 'Manual only')
  assert.equal(await card.getByRole('button', { name: 'Done', exact: true }).isEnabled(), true)
  await choose('Repeat', 'Weekly')
  assert.equal(
    await card.getByRole('textbox', { name: 'Local time', exact: true }).inputValue(),
    '18:00',
  )
  await card.getByRole('textbox', { name: 'Local time', exact: true }).fill('23:59')
  const weekday = card.getByRole('combobox', { name: 'Weekday', exact: true })
  await weekday.focus()
  await page.keyboard.press('Enter')
  await page.keyboard.press('Home')
  await page.keyboard.press('Enter')
  assert.match(await weekday.innerText(), /Monday/i)
  await choose('Repeat', 'Daily')
  assert.equal(await card.getByRole('combobox', { name: 'Weekday', exact: true }).count(), 0)
  await choose('Repeat', 'Weekly')
  assert.match(await weekday.innerText(), /Monday/i)
  assert.equal(await card.getByRole('combobox', { name: 'Range' }).count(), 0)
  assert.equal(
    await card.getByRole('textbox', { name: 'Number of days', exact: true }).inputValue(),
    '14',
  )
  assert.equal(
    await card.getByRole('textbox', { name: 'Local time', exact: true }).inputValue(),
    '23:59',
  )
  const rows = await card.evaluate((el) => {
    const fields = [
      ...el.querySelectorAll('.recipe-grid input:not([hidden]), .recipe-grid .rs-trigger'),
    ].map((node) => node.getBoundingClientRect().height)
    const body = el.querySelector('.recipe-fields')
    return { fields, fits: body.scrollWidth <= body.clientWidth + 1 }
  })
  assert.deepEqual(rows.fields, [34, 34, 34])
  assert.equal(rows.fits, true)
  await capture(page, 'recipe-light')
  await card.getByRole('button', { name: 'Done', exact: true }).click()
  const row = page.getByRole('region', { name: 'Launch review', exact: true })
  const edit = row.getByRole('button', { name: /Edit recipe/ })
  await edit.waitFor()
  assert.deepEqual(
    await row
      .getByRole('button')
      .evaluateAll((buttons) => buttons.map((button) => button.getBoundingClientRect().height)),
    [34, 34, 34],
  )
  assert.equal(await row.getByRole('textbox').count(), 0)
  await page.locator('.settings > .save').getByRole('button', { name: 'Save', exact: true }).click()
  await page.locator('.settings > .save').waitFor({ state: 'hidden' })
  const saved = (await snapshot()).prefs.recipes[0]
  assert.deepEqual(saved.types, ['custom:category'])
  assert.equal(saved.repeat, 'weekly')
  assert.equal(saved.weekday, 1)
  assert.equal(saved.days, 14)
  assert.equal(saved.range, 'relative')
  assert.equal(saved.from, '')
  assert.equal(saved.to, '')
  // Hold a real main-process run at its provider boundary, without any network.
  await row.getByRole('button', { name: 'Run', exact: true }).click()
  await row.getByRole('button', { name: 'Running…', exact: true }).waitFor()
  await app.evaluate(async () => await globalThis.recipeRequest.promise)
  assert.equal(await edit.isDisabled(), true)
  assert.equal(await row.getByRole('button', { name: 'Delete recipe', exact: true }).isDisabled(), true)
  await app.evaluate(() => globalThis.recipeResponse.resolve())
  await row
    .getByRole('status')
    .filter({ hasText: /Document created/ })
    .waitFor()
  let outputs = (await snapshot()).entries.filter((item) => item.recipeId === saved.id)
  assert.equal(outputs.length, 1)
  assert.deepEqual(outputs[0].summarySources, [source.id])
  await app.evaluate(() => {
    globalThis.recipeFail = true
  })
  await row.getByRole('button', { name: 'Run', exact: true }).click()
  await row.getByRole('alert').waitFor()
  assert.equal(await row.getByRole('button', { name: 'Run', exact: true }).isEnabled(), true)
  assert.equal((await snapshot()).entries.filter((item) => item.recipeId === saved.id).length, 1)
  console.log(
    'English light 560 px: custom type, rolling window, modal and keyboard schedule, validation, aligned controls, save, pending and error states',
  )
  await page.locator('.settings .tabs').getByRole('button', { name: 'Voice', exact: true }).click()
  const insertion = page.getByRole('combobox', { name: 'Dictation insertion', exact: true })
  await insertion.scrollIntoViewIfNeeded()
  assert.match(await insertion.textContent(), /Instantly/)
  await insertion.click()
  await page.getByRole('option', { name: 'Gradually, letter by letter', exact: true }).click()
  await page.locator('.settings > .save').getByRole('button', { name: 'Save', exact: true }).click()
  await page.locator('.settings > .save').waitFor({ state: 'hidden' })
  assert.equal((await snapshot()).prefs.dictationInsertion, 'animated')
  await page.evaluate(async () => {
    await window.resona.invoke({ op: 'uiLanguage', value: 'ru' })
    await window.resona.invoke({ op: 'settings', prefs: { theme: 'dark' } })
  })
  await app.close()
  app = await launch()
  page = await app.firstWindow()
  page.setDefaultTimeout(7000)
  page.on('pageerror', (error) => errors.push(error.message))
  await settings(true)
  const ruCard = page.getByRole('dialog', { name: 'Изменить рецепт', exact: true })
  const editRu = page.getByRole('button', { name: /Изменить рецепт · Launch review/ })
  await editRu.click()
  assert.equal(
    await ruCard.getByRole('textbox', { name: 'Название', exact: true }).inputValue(),
    'Launch review',
  )
  assert.equal(
    await ruCard.getByRole('textbox', { name: 'Местное время', exact: true }).inputValue(),
    '23:59',
  )
  assert.equal(
    await ruCard.getByRole('button', { name: 'Category', exact: true }).getAttribute('aria-pressed'),
    'true',
  )
  await capture(page, 'recipe-dark')
  await ruCard.getByRole('textbox', { name: 'Название', exact: true }).fill('Отменённая правка')
  await page.keyboard.press('Escape')
  await ruCard.waitFor({ state: 'hidden' })
  await editRu.waitFor()
  assert.equal(await page.locator('.settings > .save').count(), 0)
  assert.deepEqual((await snapshot()).prefs.recipes[0], saved)
  // Older fixed periods remain intact when repairing a removed type.
  await page.evaluate(async () => {
    const snapshot = await window.resona.invoke({ op: 'snapshot' })
    await window.resona.invoke({
      op: 'settings',
      prefs: {
        recipes: snapshot.prefs.recipes.map((recipe) => ({
          ...recipe,
          title: 'Архив',
          range: 'fixed',
          from: '2026-12-01',
          to: '2026-12-17',
          types: ['custom:removed'],
          repeat: 'manual',
        })),
      },
    })
  })
  const archive = page.getByRole('button', { name: /Изменить рецепт · Архив/ })
  await archive.click()
  const removed = ruCard.getByRole('button', { name: 'Удалённый тип: removed', exact: true })
  await removed.waitFor()
  assert.equal(await removed.getAttribute('aria-pressed'), 'true')
  await ruCard
    .getByRole('status')
    .filter({ hasText: /Выберите актуальный тип/ })
    .waitFor()
  await ruCard.getByRole('button', { name: 'Category', exact: true }).click()
  await removed.click()
  const done = ruCard.getByRole('button', { name: 'Готово', exact: true })
  await done.click()
  await page
    .locator('.settings > .save')
    .getByRole('button', { name: 'Сохранить', exact: true })
    .click()
  await page.locator('.settings > .save').waitFor({ state: 'hidden' })
  const fixed = (await snapshot()).prefs.recipes[0]
  assert.deepEqual(fixed.types, ['custom:category'])
  assert.deepEqual([fixed.range, fixed.from, fixed.to], ['fixed', '2026-12-01', '2026-12-17'])
  await archive.click()
  await ruCard.getByRole('button', { name: 'Перейти на последние дни' }).click()
  await ruCard.getByRole('textbox', { name: 'Количество дней' }).fill('9')
  await choose('Повторять', 'Каждый день')
  await done.click()
  await page
    .locator('.settings > .save')
    .getByRole('button', { name: 'Сохранить', exact: true })
    .click()
  await page.locator('.settings > .save').waitFor({ state: 'hidden' })
  const converted = (await snapshot()).prefs.recipes[0]
  assert.deepEqual(
    [converted.range, converted.days, converted.repeat, converted.from, converted.to],
    ['relative', 9, 'daily', '', ''],
  )
  await page.getByRole('button', { name: 'Удалить рецепт', exact: true }).click()
  await page
    .locator('.settings > .save')
    .getByRole('button', { name: 'Сохранить', exact: true })
    .click()
  await page.locator('.settings > .save').waitFor({ state: 'hidden' })
  assert.deepEqual((await snapshot()).prefs.recipes, [])
  await page.locator('.settings .tabs').getByRole('button', { name: 'Голос', exact: true }).click()
  const ruInsertion = page.getByRole('combobox', { name: 'Вставка диктовки', exact: true })
  await ruInsertion.scrollIntoViewIfNeeded()
  assert.match(await ruInsertion.textContent(), /Постепенно, по буквам/)
  await capture(page, 'insertion-dark')
  await ruInsertion.click()
  await page.getByRole('option', { name: 'Сразу', exact: true }).click()
  await page
    .locator('.settings > .save')
    .getByRole('button', { name: 'Сохранить', exact: true })
    .click()
  await page.locator('.settings > .save').waitFor({ state: 'hidden' })
  assert.equal((await snapshot()).prefs.dictationInsertion, 'instant')
  assert.deepEqual(errors, [])
  console.log(
    'Russian dark 560 px: reopened recipe, cancelled edit, repaired custom type, preserved and converted legacy period, deleted recipe',
  )
} catch (error) {
  if (app) await capture(await app.firstWindow(), 'recipe-failure')
  throw error
} finally {
  await app?.close()
  assert.ok(profile.startsWith(base + sep))
  await rm(profile, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 })
}
