// Run after npm run bundle: node --import tsx tests/assistant-workflow.mjs
import { _electron as electron } from 'playwright'
import assert from 'node:assert/strict'
import { mkdtemp, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve, sep } from 'node:path'
import { Vault } from '../desktop/vault.ts'
import { entry } from '../desktop/domain.ts'
import { libraryLocation } from '../desktop/library-location.ts'
import manifest from '../package.json' with { type: 'json' }

const base = await realpath(tmpdir())
const profile = await mkdtemp(join(base, 'resona-assistant-ui-'))
assert.ok(profile.startsWith(join(base, 'resona-assistant-ui-')))
const root = libraryLocation(profile)
const keychain = { isAsyncEncryptionAvailable: async () => false }
const env = { ...process.env }
delete env.ELECTRON_RUN_AS_NODE
let app
try {
  const vault = await Vault.open(root, keychain)
  const recipe = {
    id: crypto.randomUUID(),
    title: 'Saved weekly recipe',
    prompt: 'Summarize meeting decisions.',
    types: ['meeting'],
    range: 'relative',
    days: 7,
    from: '',
    to: '',
    repeat: 'manual',
    time: '18:00',
    weekday: 5,
    since: Date.now(),
  }
  vault.settings({
    ...vault.prefs,
    onboarded: true,
    modelsReviewed: true,
    uiLanguage: 'en',
    theme: 'light',
    listen: false,
    showObjects: true,
    assistantEnabled: true,
    assistantProvider: 'openai',
    assistantModel: 'test-model',
    keys: { ...vault.prefs.keys, openai: 'synthetic-no-network-key' },
    recipes: [recipe],
  })
  const meetings = Array.from({ length: 20 }, (_, i) =>
    vault.put({
      ...entry('meeting', 'Meeting ' + i, 'synthetic'),
      status: 'ready',
      notes: `Decision-${i}. ` + (i === 0 ? 'Long source. '.repeat(4000) : 'Discussed the launch.'),
    }),
  )
  const summary = vault.put({
    ...entry('note', 'Weekly fixture', 'synthetic'),
    status: 'ready',
    notes: 'Summary of meetings',
    summarySources: meetings.map((item) => item.id),
  })
  vault.put({ ...entry('dictation', 'Excluded dictation', 'synthetic'), status: 'ready' })
  await writeFile(
    join(profile, 'installation.json'),
    JSON.stringify({ language: 'en', appVersion: manifest.version }),
  )
  app = await electron.launch({
    args: [resolve('.'), '--user-data-dir=' + profile, '--lang=en-US'],
    env,
    timeout: 15000,
  })
  assert.equal(await realpath(await app.evaluate(({ app }) => app.getPath('userData'))), profile)
  // The actual main-process assistant pipeline runs, but every provider call stays in-process.
  await app.evaluate(() => {
    globalThis.assistantRequests = []
    globalThis.fetch = async (url, init) => {
      if (!String(url).endsWith('/chat/completions'))
        throw Error('Network disabled for assistant UI test')
      const request = JSON.parse(String(init.body))
      const payload = JSON.parse(request.messages[1].content)
      globalThis.assistantRequests.push(payload)
      const content = request.messages[0].content.includes('Resona library assistant')
        ? JSON.stringify({
            answer:
              '## Decisions\n\n**Formatted answer** [1]\n\n| Action | Owner |\n| --- | --- |\n| Launch | Team |',
            document: {
              name: 'decisions.md',
              title: 'Decision document',
              content: '# Decisions\n\n- Launch the project.',
            },
          })
        : '# Recipe output\n\n- Meetings reviewed.'
      return Response.json({ choices: [{ message: { content } }] })
    }
  })
  const page = await app.firstWindow()
  page.setDefaultTimeout(7000)
  const rendererErrors = []
  page.on('pageerror', (error) => rendererErrors.push(error.message))
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setSize(1024, 740))
  await page.getByRole('button', { name: 'Assistant', exact: true }).click()
  const input = page.getByRole('textbox', { name: 'Ask assistant', exact: true })
  await input.fill('@')
  assert.equal(await page.getByRole('option', { name: /Excluded dictation/ }).count(), 0)
  await input.fill('@Weekly fixture')
  await page.getByRole('option', { name: /Weekly fixture/ }).click()
  await input.fill('Create a Markdown file from the selected weekly report')
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  const answer = page.locator('.assistant-turn .rd-note-markdown')
  await answer.getByRole('heading', { name: 'Decisions', exact: true }).waitFor()
  assert.equal(await answer.locator('strong').innerText(), 'Formatted answer')
  assert.equal(await answer.locator('th').count(), 2)
  await page
    .locator('.assistant-context-note')
    .getByText(/Source excerpts/)
    .waitFor()
  const payload = await app.evaluate(() => globalThis.assistantRequests[0])
  assert.equal(payload.sources.length, 21)
  for (let i = 0; i < 20; i++)
    assert.ok(payload.sources.some((source) => source.excerpt.includes(`Decision-${i}.`)))
  assert.equal(payload.coverage.truncated, true)
  assert.equal(payload.sources[0].href, '#resona-entry-' + summary.id)
  await page.getByRole('button', { name: /Review and create file/ }).click()
  const review = page.getByRole('dialog', { name: 'Create Markdown file', exact: true })
  await review.getByRole('heading', { name: 'Decisions', exact: true }).waitFor()
  await review.getByRole('button', { name: 'Create file', exact: true }).click()
  const object = page.getByRole('dialog', { name: 'Edit object', exact: true })
  await object.waitFor()
  await object.getByRole('button', { name: 'Open', exact: true }).click()
  const document = page.getByRole('dialog', { name: 'decisions.md', exact: true })
  await document.getByRole('heading', { name: 'Decisions', exact: true }).waitFor()
  await page.keyboard.press('Escape')
  await page.keyboard.press('Escape')
  await input.click()
  await page.getByRole('button', { name: /Open file.*decisions.md/ }).waitFor()
  console.log(
    'English light: formatted answer, twenty linked meetings, context limits, reviewed file saved and opened',
  )

  await page.evaluate(async () => {
    await window.resona.invoke({ op: 'uiLanguage', value: 'ru' })
    await window.resona.invoke({ op: 'settings', prefs: { theme: 'dark' } })
  })
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setSize(560, 670))
  await page.waitForFunction(() => document.documentElement.dataset.theme === 'dark')
  const ruInput = page.locator('.library-input textarea')
  await ruInput.click()
  const fits = await page.locator('.library-results').evaluate((el) => {
    const box = el.getBoundingClientRect()
    return box.x >= 0 && box.right <= innerWidth && el.scrollWidth <= el.clientWidth + 1
  })
  assert.equal(fits, true)
  await page.getByRole('button', { name: 'Рецепты ассистента', exact: true }).click()
  const recipes = page.getByRole('dialog', { name: 'Рецепты ассистента', exact: true })
  await recipes.getByRole('button', { name: 'Saved weekly recipe', exact: true }).click()
  await page.getByRole('heading', { name: 'Saved weekly recipe', exact: true }).waitFor()
  await app.close()
  app = undefined
  const reopened = await Vault.open(root, keychain)
  const file = reopened
    .all()
    .find((item) => item.objects.some((topic) => topic.file?.name === 'decisions.md'))
  assert.ok(file)
  assert.equal(
    reopened.attachment(file.id, file.objects[0].file.id).toString(),
    '# Decisions\n\n- Launch the project.',
  )
  const output = reopened.all().find((item) => item.recipeId === recipe.id)
  assert.ok(output?.notes.includes('Recipe output'))
  assert.equal(output.summarySources.length, 20)
  assert.deepEqual(rendererErrors, [])
  console.log('Russian dark 560 px: chat fits, saved recipe runs and opens a persistent note')
} finally {
  await app?.close()
  assert.ok(profile.startsWith(base + sep))
  await rm(profile, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 })
}
