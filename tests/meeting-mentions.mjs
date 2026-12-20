// Windows, after npm run build. Capture only this isolated test instance, without the microphone.
import { _electron as electron } from 'playwright'
import assert from 'node:assert/strict'
import { mkdir, mkdtemp, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve, sep } from 'node:path'
import { Vault } from '../desktop/vault.ts'
import { entry } from '../desktop/domain.ts'
import { libraryLocation } from '../desktop/library-location.ts'
import manifest from '../package.json' with { type: 'json' }

assert.equal(process.platform, 'win32')
const base = await realpath(tmpdir())
const profile = await mkdtemp(join(base, 'resona-meeting-mentions-'))
const env = { ...process.env }
delete env.ELECTRON_RUN_AS_NODE
let app
async function capture(page, name) {
  if (!env.RESONA_UI_ARTIFACTS) return
  await mkdir(env.RESONA_UI_ARTIFACTS, { recursive: true })
  await page.screenshot({ path: join(env.RESONA_UI_ARTIFACTS, name + '.png') })
}
try {
  const vault = await Vault.open(libraryLocation(profile), {
    isAsyncEncryptionAvailable: async () => false,
  })
  vault.settings({
    ...vault.prefs,
    onboarded: true,
    modelsReviewed: true,
    autoTranscribe: false,
    uiLanguage: 'en',
    meetingsEnabled: true,
    showObjects: true,
    theme: 'dark',
    glass: true,
    listen: false,
  })
  const note = vault.put({ ...entry('note', 'Travel plan', 'synthetic'), status: 'ready' })
  vault.put({
    ...entry('meeting', 'Design review', 'synthetic'),
    status: 'ready',
    objects: [{ id: 'project-alpha', title: 'Alpha', type: 'project', at: 0, aliases: ['Roadmap'] }],
  })
  await writeFile(
    join(profile, 'installation.json'),
    JSON.stringify({ language: 'en', appVersion: manifest.version }),
  )
  app = await electron.launch({ args: [resolve('.'), '--user-data-dir=' + profile], env })
  assert.equal(await realpath(await app.evaluate(({ app }) => app.getPath('userData'))), profile)
  const page = await app.firstWindow()
  page.setDefaultTimeout(7500)
  page.on('pageerror', (e) => console.error(e.message))
  const invoke = (cmd) => page.evaluate((cmd) => window.resona.invoke(cmd), cmd)
  await page.locator('main .toolbar').waitFor()
  const owner = await app.evaluate(() => process.pid)
  let source
  for (let i = 0; i < 20 && !source; i++) {
    source = (await invoke({ op: 'apps' })).find((x) => x.pid === owner)
    if (!source) await new Promise((resolve) => setTimeout(resolve, 150))
  }
  assert.ok(source && source.pid > 0, 'Test app must appear as an isolated audio source')
  await invoke({ op: 'start', kind: 'meeting', mic: false, pid: source.pid, source: source.name })
  async function mention(win, query, href, name) {
    await win.keyboard.insertText('@')
    const picker = win.locator('.note-reference-menu:popover-open')
    await picker.waitFor({ timeout: 5000 })
    if (win.url().endsWith('#mini')) {
      assert.ok(
        await picker.evaluate((el) => {
          const { top, left, right, bottom } = el.getBoundingClientRect()
          return (
            Math.min(top, left, innerWidth - right, innerHeight - bottom) >= 17 &&
            getComputedStyle(el).backdropFilter.includes('blur(')
          )
        }),
      )
    }
    await capture(win, name + '-picker')
    await picker.getByRole('combobox').fill(query)
    await picker.getByRole('option').first().waitFor({ timeout: 5000 })
    await win.keyboard.press('Enter')
    await win
      .locator('.note-content [data-note-href="' + href + '"] svg')
      .first()
      .waitFor({ timeout: 5000 })
  }
  const objectHref = '#resona-object-project-alpha'
  const noteHref = '#resona-entry-' + note.id
  let id
  try {
    await page.locator('.recording-draft-title').fill('Meeting mentions')
    await page.keyboard.press('Enter')
    await page.keyboard.insertText('First **line**')
    await page.keyboard.press('Enter')
    await mention(page, 'Roadmap', objectHref, 'meeting')
    const snapshot = await invoke({ op: 'snapshot' })
    assert.equal(snapshot.active.hasMic, false)
    assert.equal(snapshot.activeInput.input.pid, owner)
    id = snapshot.active.entryId
    await invoke({ op: 'mini' })
    const mini =
      app.windows().find((w) => w.url().endsWith('#mini')) ??
      (await app.waitForEvent('window', { predicate: (w) => w.url().endsWith('#mini') }))
    mini.setDefaultTimeout(7500)
    await mini.waitForFunction(() => !document.hidden)
    await mini.locator('.recording-notes .note-reference-chip').waitFor()
    await mini.locator('.recording-notes').click()
    await mini.keyboard.press('Control+End')
    await mention(mini, 'Travel', noteHref, 'meeting-mini')
    await capture(mini, 'meeting-mini-notes')
    await mini.evaluate(() => window.resona.invoke({ op: 'library' }))
    await page.waitForFunction(() => !document.hidden)
    await page.locator('.recording-notes .note-reference-chip').nth(1).waitFor()
    await capture(page, 'meeting-dock')
  } finally {
    await invoke({ op: 'stop' })
  }
  await page.locator('.recorder .record').waitFor()
  const saved = (await invoke({ op: 'snapshot' })).entries.find((e) => e.id === id)
  assert.equal(saved.recordingNotes, 'First **line**\n@Alpha @Travel plan ')
  assert.deepEqual(
    saved.recordingMentions.map((m) => m.href),
    [objectHref, noteHref],
  )
  console.log('Both windows retained literal text and two references when stopping the meeting')
  await page.getByText('Meeting mentions', { exact: true }).first().click()
  await page.locator('.rd-tabs').getByText('Note', { exact: true }).click()
  await page.locator('.recording-context .note-reference-chip').nth(1).waitFor()
  await page.locator('.rd-notes .note-content').click()
  await mention(page, 'Alpha', objectHref, 'meeting-saved')
  await mention(page, 'Travel', noteHref, 'meeting-saved-second')
  await page.getByRole('button', { name: 'Preview', exact: true }).click()
  await page.locator('.rd-notes .note-entry-link').nth(1).waitFor()
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await page.getByText('Unsaved changes').waitFor({ state: 'hidden' })
  await capture(page, 'meeting-saved')
  await page.locator('.recording-context').getByRole('button', { name: 'Alpha' }).click()
  await page.locator('dialog:modal').waitFor()
  await page.keyboard.press('Escape')
  await page.locator('.recording-context').getByRole('button', { name: 'Travel plan' }).click()
  await page.locator('.rd-page').getByText('Travel plan', { exact: true }).first().waitFor()
  console.log('Saved meeting note picker and navigation to objects and other notes passed')
} catch (error) {
  if (app)
    for (const [i, page] of app.windows().entries())
      if (
        !page.isClosed() &&
        page.url().includes('index.html') &&
        (await page.evaluate(() => !document.hidden))
      )
        await capture(page, 'meeting-failure-' + i).catch(() => {})
  throw error
} finally {
  await app?.close()
  assert.ok(
    profile.startsWith(base + sep) && profile.startsWith(join(base, 'resona-meeting-mentions-')),
  )
  await rm(profile, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 })
}
