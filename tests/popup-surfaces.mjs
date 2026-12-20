// After npm run bundle: node --import tsx tests/popup-surfaces.mjs
import { _electron as electron } from 'playwright'
import assert from 'node:assert/strict'
import { mkdir, mkdtemp, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve, sep } from 'node:path'
import { PNG } from 'pngjs'
import { Vault } from '../desktop/vault.ts'
import { entry } from '../desktop/domain.ts'
import { libraryLocation } from '../desktop/library-location.ts'
import manifest from '../package.json' with { type: 'json' }

const base = await realpath(tmpdir())
const env = { ...process.env }
delete env.ELECTRON_RUN_AS_NODE
const output = env.RESONA_UI_ARTIFACTS
if (output) await mkdir(output, { recursive: true })

// A backdrop-filter declaration alone passed even with perfectly legible text
// underneath. Compare two opposite stripe phases through the rendered surface.
async function checkPixels(page, host, surface) {
  const rect = await surface.boundingBox()
  await host.evaluate((node) => {
    const probe = document.createElement('div')
    probe.id = 'contrast-probe'
    probe.style.cssText =
      'position:fixed;inset:0;pointer-events:none;z-index:9999;background:repeating-linear-gradient(90deg,black 0 4px,white 4px 8px)'
    node.append(probe)
  })
  const capture = async () => PNG.sync.read(await page.screenshot({ scale: 'css' }))
  const a = await capture()
  await page.locator('#contrast-probe').evaluate((probe) => (probe.style.backgroundPositionX = '4px'))
  const b = await capture()
  function difference(x, y, w, h) {
    let total = 0
    for (let i = 0; i < h; i++)
      for (let j = 0; j < w; j++) {
        const index = ((Math.floor(y) + i) * a.width + Math.floor(x) + j) * 4
        total += Math.abs(a.data[index] - b.data[index])
      }
    return total / (w * h)
  }
  const inside = difference(rect.x + 12, rect.y + 12, Math.floor(rect.width - 24), 18)
  assert.ok(inside < 6, 'Sharp layer under popup: ' + inside)
  if (await surface.evaluate((el) => el.matches('dialog'))) {
    const outside = difference(44, 60, 32, 90)
    assert.ok(outside < 6, 'Sharp layer under scrim: ' + outside)
    // A flat grey strip must not brighten or darken towards the window edge.
    await page.locator('#contrast-probe').evaluate((probe) => (probe.style.background = '#bbb'))
    const flat = await capture()
    // Sample in the corners, clear of the dialog and its shadow at 560px.
    const row = 32 * flat.width * 4
    const center = flat.data[row + 32 * 4]
    const edge = Math.max(
      ...[
        row + 4,
        row + (flat.width - 2) * 4,
        (flat.width + 32) * 4,
        ((flat.height - 2) * flat.width + 32) * 4,
        (flat.width + 1) * 4,
      ].map((i) => Math.abs(flat.data[i] - center)),
    )
    assert.ok(edge < 6, 'Window edge halo: ' + edge)
  }
  await page.locator('#contrast-probe').evaluate((probe) => probe.remove())
}

// Backdrop filters can blend the Windows window material a second time.
// Check the retained alpha of the actual Electron frame, including cards.
async function checkGraphGlass(app, page) {
  const view = page.locator('.object-graph-viewport')
  const rect = await view.boundingBox()
  const frame = await app.evaluate(async ({ BrowserWindow }) =>
    (
      await BrowserWindow.getAllWindows()
        .find((w) => w.isVisible())
        .webContents.capturePage()
    )
      .toPNG()
      .toString('base64'),
  )
  const png = PNG.sync.read(Buffer.from(frame, 'base64'))
  const scale = png.width / (await page.evaluate(() => innerWidth))
  const transmission = ({ x, y, width, height }) => {
    let best = 0
    for (let i = Math.ceil((y + 6) * scale); i < (y + height - 6) * scale; i++)
      for (let j = Math.ceil((x + 6) * scale); j < (x + width - 6) * scale; j++)
        best = Math.max(best, 255 - png.data[4 * (i * png.width + j) + 3])
    return best
  }
  const canvas = transmission(rect)
  // Some runners expose an opaque framebuffer. The colour test below
  // still exercises those renderers.
  const surfaces = page.locator(
    '.rd-object-toolbar :is(.rd-views button,.rs-trigger,.type-settings,.rd-create-object), .library-input,.object-graph-tools,.object-graph-node',
  )
  const boxes = await surfaces.evaluateAll((els) =>
    els.map((el) => ({
      rect: el.getBoundingClientRect().toJSON(),
      name: el.className,
      accent: el.matches('.rd-create-object'),
    })),
  )
  const style = await page.addStyleTag({
    content: 'main:has(.object-graph) {background:#0b205c !important}',
  })
  const blue = PNG.sync.read(await page.screenshot({ scale: 'css' }))
  await style.evaluate(
    (el) => (el.textContent = 'main:has(.object-graph) {background:#5c200b !important}'),
  )
  const red = PNG.sync.read(await page.screenshot({ scale: 'css' }))
  await style.evaluate((el) => el.remove())
  for (const { rect, name, accent } of boxes) {
    const through = transmission(rect)
    const minimum = accent ? 0.18 : 0.4
    assert.ok(through >= canvas * minimum, name + ' lost window tint ' + through + '/' + canvas)
    let difference = 0
    for (let y = Math.ceil(rect.y + 6); y < rect.bottom - 6; y++)
      for (let x = Math.ceil(rect.x + 6); x < rect.right - 6; x++) {
        const index = 4 * (y * blue.width + x)
        difference = Math.max(difference, red.data[index] - blue.data[index])
      }
    assert.ok(difference >= 81 * minimum, name + ' obscures colour ' + difference)
  }
}

// Toggle the actual graph background. A contrast probe above it alone
// cannot catch dots painted by an ancestor outside the filtered layer.
async function checkGrid(page, bare = false) {
  const view = page.locator('.object-graph-viewport')
  const hidden =
    bare &&
    (await page.addStyleTag({
      content: '.object-graph-world {visibility:hidden} .graph-underlay {mask:none !important}',
    }))
  const read = async () => PNG.sync.read(await page.screenshot({ scale: 'css' }))
  const on = await read()
  await view.evaluate((el) => (el.dataset.grid = 'false'))
  const off = await read()
  await view.evaluate((el) => (el.dataset.grid = 'true'))
  const peak = ({ x, y, width, height }) => {
    let max = 0
    for (let i = Math.ceil(y + 7); i < y + height - 7; i++)
      for (let j = Math.ceil(x + 7); j < x + width - 7; j++) {
        const p = 4 * (i * on.width + j)
        max = Math.max(max, Math.abs(on.data[p] - off.data[p]))
      }
    return max
  }
  const canvas = await view.boundingBox()
  assert.ok(peak(canvas) > 8, 'Grid not visible on the canvas')
  const targets = page.locator(
    '.rd-object-toolbar :is(.rd-views button,.rs-trigger,.type-settings,.rd-create-object),.graph-link-status,.library-bar,.object-graph-tools' +
      (bare ? '' : ',.object-graph-node'),
  )
  for (const node of await targets.all()) {
    const delta = peak(await node.boundingBox())
    assert.ok(
      delta <= 5,
      'Sharp grid under ' +
        (await node.textContent()) +
        (await node.getAttribute('class')) +
        ': ' +
        delta,
    )
  }
  if (hidden) await hidden.evaluate((el) => el.remove())
}

// Isolate the source mask over a bright texture. Its blur must reach the
// inside edge while leaving the pixels just outside the curved corners alone.
async function checkSearchEdge(page) {
  const rect = await page.locator('.library-input').boundingBox()
  const style = await page.addStyleTag({
    content: `
    .library-bar {visibility:hidden}
    main > .scroll::after {content:"";position:fixed;inset:0;pointer-events:none;z-index:9999;background:repeating-linear-gradient(90deg,#999 0 4px,#fff 4px 8px)}
  `,
  })
  const read = async () => PNG.sync.read(await page.screenshot({ scale: 'css' }))
  const masked = await read()
  const plainStyle = await page.addStyleTag({
    content: 'main > .scroll {filter:var(--dock-blur,blur(0px)) !important}',
  })
  const plain = await read()
  await plainStyle.evaluate((el) => el.remove())
  await style.evaluate((el) => el.remove())
  const r = rect.height / 2
  let outside = 0,
    inside = 0
  for (let y = Math.floor(rect.y) - 3; y < rect.y + r; y++)
    for (let x = Math.floor(rect.x) - 3; x < rect.x + rect.width + 3; x++) {
      const index = (y * plain.width + x) * 4
      const delta = Math.abs(plain.data[index] - masked.data[index])
      const dx = Math.max(0, rect.x + r - x - 0.5, x + 0.5 - rect.x - rect.width + r)
      const distance = Math.hypot(dx, y + 0.5 - rect.y - r) - r
      if (distance > 1.5) outside = Math.max(outside, delta)
      if (distance < -3) inside = Math.max(inside, delta)
    }
  assert.ok(outside < 5 && inside > 20, JSON.stringify({ rect, outside, inside }))
}

for (const language of ['ru', 'en'])
  for (const theme of ['dark', 'light']) {
    const profile = await mkdtemp(join(base, 'resona-popup-'))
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
        showDictations: true,
        quitToTray: true,
        showBetaBadges: false,
        uiLanguage: language,
        theme,
        glass: true,
        listen: false,
      })
      for (const [i, title] of [
        'Studio',
        'Ada',
        'Launch',
        'Research',
        'Reports',
        'Sprint',
        'Alex',
        'Daily',
        'Review',
        'Planning',
      ].entries())
        vault.put({
          ...entry('meeting', title + ' meeting', 'synthetic'),
          status: 'ready',
          objects: [{ id: 'o-' + i, title, type: i % 2 ? 'person' : 'project', at: 0 }],
        })
      const track = { name: 'mic-000000.flac', channel: 'mic', start: 0, samples: 32000 }
      const dictation = vault.put({
        ...entry('dictation', 'Test', 'synthetic'),
        duration: 2000,
        tracks: [track],
        status: 'ready',
        segments: [{ channel: 'mic', start: 0, end: 2000, text: 'Align the play button.' }],
      })
      vault.audio(dictation.id, track.name, Buffer.alloc(64))
      await writeFile(
        join(profile, 'installation.json'),
        JSON.stringify({ language, appVersion: manifest.version }),
      )
      app = await electron.launch({ args: [resolve('.'), '--user-data-dir=' + profile], env })
      assert.equal(await realpath(await app.evaluate(({ app }) => app.getPath('userData'))), profile)
      const page = await app.firstWindow()
      page.setDefaultTimeout(12000)
      const ru = language === 'ru'
      const button = (name) => page.getByRole('button', { name, exact: true })
      const modal = page.locator('dialog:modal')
      const editor = page.locator('.object-editor .note-content')
      const picker = page.locator('.note-reference-menu:popover-open')
      const resize = async (width) => {
        await app.evaluate(
          ({ BrowserWindow }, w) =>
            BrowserWindow.getAllWindows()
              .find((w) => w.isVisible())
              .setSize(w, w === 560 ? 670 : 748),
          width,
        )
        await page.waitForFunction((w) => Math.abs(innerWidth - w) < 20, width)
      }
      await page.locator('main .toolbar').waitFor()
      await page.evaluate(() =>
        localStorage.setItem('resona.graph-options.v1', JSON.stringify({ physics: false })),
      )
      await resize(1030)
      await page.locator('aside .beta-badge').first().waitFor()
      await page
        .locator('aside')
        .getByRole('button', { name: ru ? 'Объекты' : 'Objects', exact: true })
        .click()
      const studio = page.locator('.rd-occurrence').getByText('Studio', { exact: true })
      await studio.waitFor()
      const badge = page.locator('.section-title .beta-badge')
      await badge.hover()
      const tooltip = page.locator('.hint-bubble:popover-open')
      await tooltip.waitFor()
      await page.keyboard.down('Control')
      assert.ok(await tooltip.isVisible())
      await page.keyboard.up('Control')
      await page.keyboard.press('Escape')
      await tooltip.waitFor({ state: 'hidden' })
      if (process.platform === 'win32') {
        const centers = await page
          .locator('.sidebar-version,.section-title .beta-badge,aside button .beta-badge')
          .evaluateAll((nodes) =>
            nodes.map((el) => {
              const { top, height } = el.getBoundingClientRect()
              const button = el.closest('aside button')?.getBoundingClientRect()
              return { y: top + height / 2, parent: button && button.top + button.height / 2 }
            }),
          )
        assert.equal(centers.length, 3)
        const [version, side, heading] = centers
        assert.ok(
          Math.abs(version.y - heading.y) < 1 && Math.abs(side.y - side.parent) < 1,
          JSON.stringify(centers),
        )
      }
      for (const glass of [true, false]) {
        await page.evaluate(
          (glass) => window.resona.invoke({ op: 'settings', prefs: { glass } }),
          glass,
        )
        await page.waitForFunction(
          (glass) => document.documentElement.dataset.glass === String(glass),
          glass,
        )
        const prefix = [language, theme, glass ? 'glass' : 'solid'].join('-')
        const capture = async (name, surface) => {
          await surface.waitFor()
          await page.evaluate(async () => {
            await document.fonts.ready
            await Promise.allSettled(
              document
                .getAnimations()
                .filter(
                  (a) =>
                    a.effect?.getTiming().iterations === 1 &&
                    a.playState === 'running' &&
                    a.timeline === document.timeline,
                )
                .map((a) => a.finished),
            )
          })
          assert.equal(
            await surface.evaluate((el) =>
              el.matches('.graph-link-status')
                ? getComputedStyle(document.querySelector('.object-graph-viewport')).filter.includes(
                    '#graph-blur',
                  )
                : getComputedStyle(el).backdropFilter.includes('blur('),
            ),
            glass,
            name,
          )
          if (output) await page.screenshot({ path: join(output, prefix + '-' + name + '.png') })
        }
        await resize(1030)
        if (glass) await checkSearchEdge(page)
        await button(ru ? 'Помощь и обновления' : 'Help and updates').click()
        await capture('help', modal)
        assert.equal(await modal.getByText(ru ? 'Настроить по шагам' : 'Step-by-step setup').count(), 0)
        if (glass) await checkPixels(page, page.locator('#root'), modal)
        await page.keyboard.press('Escape')
        await page.locator('.sidebar-version').click()
        await capture('updates', modal)
        if (glass) await checkPixels(page, page.locator('#root'), modal)
        await page.keyboard.press('Escape')
        for (const width of [1030, 560]) {
          await resize(width)
          await studio.click()
          await capture('editor-' + width, modal)
          for (const selector of [
            '.object-editor-heading',
            '.object-combobox-input',
            '.object-editor .actions',
          ]) {
            const heights = await modal
              .locator(selector)
              .locator('input, button')
              .evaluateAll((nodes) =>
                nodes.map((node) => node.getBoundingClientRect().height).filter(Boolean),
              )
            assert.ok(heights.length >= 2 && new Set(heights).size === 1, selector + ' ' + heights)
          }
          if (glass) await checkPixels(page, page.locator('#root'), modal)
          await editor.click()
          for (const focus of ['pointer', 'keyboard']) {
            if (focus === 'keyboard') {
              await page.keyboard.press('Shift+Tab')
              await page.keyboard.press('Tab')
            }
            assert.ok(
              await editor.evaluate(
                (el) =>
                  document.activeElement === el &&
                  [el, el.parentElement].every((node) => {
                    const style = getComputedStyle(node)
                    return style.outlineStyle === 'none' && style.boxShadow === 'none'
                  }) &&
                  getComputedStyle(el.parentElement).backgroundColor !== 'rgba(0, 0, 0, 0)',
              ),
              focus,
            )
          }
          await editor.fill('@')
          await picker.getByRole('option').nth(1).hover()
          await capture('picker-' + width, picker)
          const layout = await picker.evaluate((el) => {
            const [a, b] = Array.from(el.querySelectorAll('button'), (node) =>
              node.getBoundingClientRect(),
            )
            const icon = el.querySelector('svg').getBoundingClientRect()
            const input = el.querySelector('input')
            const box = input.getBoundingClientRect()
            const panel = el.getBoundingClientRect()
            return {
              gap: b.top - a.bottom,
              offset: icon.top + icon.height / 2 - box.top - box.height / 2,
              fill: getComputedStyle(input).backgroundColor,
              clipped:
                panel.bottom > innerHeight ||
                panel.top < 0 ||
                panel.right > innerWidth ||
                panel.left < 0,
            }
          })
          assert.ok(
            layout.gap >= 3 &&
              Math.abs(layout.offset) < 1 &&
              !layout.clipped &&
              layout.fill === 'rgba(0, 0, 0, 0)',
            JSON.stringify(layout),
          )
          if (glass) await checkPixels(page, modal.locator('.modal'), picker)
          await page.keyboard.press('Escape')
          await modal.locator('.object-editor-heading .rs-trigger').first().click()
          await capture('type-' + width, modal.locator('.rs-popover:popover-open'))
          if (glass)
            await checkPixels(page, modal.locator('.modal'), modal.locator('.rs-popover:popover-open'))
          await page.keyboard.press('Escape')
          await modal.getByRole('button', { name: ru ? 'Отмена' : 'Cancel', exact: true }).click()
          await modal.waitFor({ state: 'hidden' })
          await button(ru ? 'Граф' : 'Graph').click()
          const tools = page.locator('.object-graph-tools')
          await tools.waitFor()
          const nav = page.locator(
            '.rd-object-toolbar :is(.rd-views button, .type-settings, .rs-trigger, .rd-create-object)',
          )
          await page.mouse.move(1, 1)
          await page.waitForFunction(() =>
            document
              .querySelector('.rd-object-toolbar')
              .getAnimations({ subtree: true })
              .every((a) => a.playState !== 'running'),
          )
          const treatments = await nav.evaluateAll((buttons) =>
            buttons.map((button) => {
              const style = getComputedStyle(button)
              const ctx = document.createElement('canvas').getContext('2d')
              ctx.fillStyle = style.backgroundColor
              ctx.fillRect(0, 0, 1, 1)
              return {
                alpha: ctx.getImageData(0, 0, 1, 1).data[3],
                stroke: style.boxShadow,
                filter: style.backdropFilter,
              }
            }),
          )
          assert.ok(
            treatments.length === 5 &&
              treatments.every(({ alpha, stroke, filter }) =>
                glass
                  ? alpha > 0 && alpha < 255 && filter === 'none'
                  : alpha === 255 && stroke.includes('0.5px') && filter === 'none',
              ),
            JSON.stringify(treatments),
          )
          const resting = await page
            .locator(
              '.rd-object-toolbar :is(.rd-views button[aria-pressed=false], .type-settings, .rs-trigger)',
            )
            .evaluateAll((els) => els.map((el) => getComputedStyle(el).backgroundColor))
          assert.equal(new Set(resting).size, 1, JSON.stringify(resting))
          if (glass) {
            await checkGraphGlass(app, page)
            await page.locator('.graph-link-handle').first().focus()
            await page.keyboard.press('Enter')
            const status = page.locator('.graph-link-status')
            await capture('link-' + width, status)
            await checkGrid(page)
            await checkGrid(page, true)
            await checkPixels(page, page.locator('.object-graph-viewport'), status)
            await status.locator('button').click()
            await status.waitFor({ state: 'hidden' })
            await checkPixels(
              page,
              page.locator('.object-graph-viewport'),
              page.locator('.library-bar'),
            )
            await checkPixels(
              page,
              page.locator('.object-graph-viewport'),
              button(ru ? 'Граф' : 'Graph'),
            )
            await checkPixels(
              page,
              page.locator('.object-graph-viewport'),
              page.locator('.rd-object-toolbar .rs-trigger'),
            )
          }
          if (glass) await checkPixels(page, page.locator('.object-graph-viewport'), tools)
          assert.ok(
            await tools.evaluate(
              (el) =>
                el.children.length >= 5 &&
                [...el.children].every((btn) => {
                  const { width, height } = btn.getBoundingClientRect()
                  return width === height && getComputedStyle(btn).borderRadius === '50%'
                }),
            ),
          )
          await button(ru ? 'Вид графа' : 'Graph appearance').click()
          await capture('graph-' + width, page.locator('.graph-options'))
          const rows = await page.locator('.graph-options > :is(label, div)').evaluateAll((nodes) =>
            nodes.map((row) => {
              const { height } = row.getBoundingClientRect()
              const text = row.firstElementChild.getBoundingClientRect()
              const control = row.querySelector('button').getBoundingClientRect()
              return { height, center: text.top + text.height / 2, control: control.height }
            }),
          )
          assert.ok(
            rows.length === 5 &&
              rows.every(
                ({ height, center, control }, i) =>
                  height === rows[0].height &&
                  control <= height &&
                  Math.abs(center - rows[0].center - i * (height + 8)) < 1,
              ),
            JSON.stringify(rows),
          )
          if (glass) await checkPixels(page, page.locator('#root'), page.locator('.graph-options'))
          await page.keyboard.press('Escape')
          await button(ru ? 'Лента' : 'Timeline').click()
        }
        console.log(prefix, 'passed at 1030 and 560')
      }
      await resize(1030)
      await button(ru ? 'Диктовки' : 'Dictations').click()
      const copy = page.locator('.dictation-copy.compact')
      const play = page.locator('.dictation-row .play')
      await copy.hover()
      await play.waitFor()
      const left = async (item) => (await item.boundingBox()).x
      assert.equal(await left(copy), await left(play))
      assert.equal(await left(copy.locator('.dictation-words')), await left(play.locator('svg')))
      if (output)
        await page.screenshot({ path: join(output, language + '-' + theme + '-dictation.png') })
      if (process.platform === 'win32') {
        await app.evaluate(({ Notification }) => {
          globalThis.closeNotices = []
          Notification.isSupported = () => true
          Notification.prototype.show = function () {
            globalThis.closeNotices.push(this)
          }
        })
        const window = await app.browserWindow(page)
        await window.evaluate((win) => {
          globalThis.hidden = new Promise((resolve) => {
            const timeout = setTimeout(() => resolve(false), 5000)
            win.once('hide', () => {
              clearTimeout(timeout)
              resolve(true)
            })
          })
        })
        await button(ru ? 'Скрыть библиотеку' : 'Hide library').click()
        assert.ok(await app.evaluate(() => globalThis.hidden), 'Closing should hide the library')
        assert.equal(await window.evaluate((win) => win.isVisible()), false)
        const notices = await app.evaluate(() => {
          const bodies = globalThis.closeNotices.map((n) => n.body)
          globalThis.closeNotices[0]?.emit('click')
          return bodies
        })
        assert.equal(notices.length, 1)
        assert.match(notices[0], ru ? /в трее/ : /system tray/)
        assert.equal(await window.evaluate((win) => win.isVisible()), true)
        await window.dispose()
      }
      await button(ru ? 'Настройки' : 'Settings').click()
      await page
        .locator('.settings .tabs')
        .getByText(ru ? 'Система' : 'System', { exact: true })
        .click()
      await page.locator('.settings .guide-launch').click()
      await modal.locator('.setup-guide').waitFor()
    } finally {
      await app?.close()
      assert.ok(profile.startsWith(base + sep) && profile.startsWith(join(base, 'resona-popup-')))
      await rm(profile, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 })
    }
  }
