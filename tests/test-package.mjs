import { _electron as electron } from 'playwright'
import { tsImport } from 'tsx/esm/api'
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import buildChannel from '../scripts/build-channel.cjs'

const channel = buildChannel()
assert.ok(channel.test && channel.version.includes('-beta.'), 'Expected a versioned Test package')
const windows = process.platform === 'win32'
const base = resolve(channel.output, windows ? 'win-unpacked' : 'mac-arm64')
const executablePath = windows
  ? join(base, channel.productName + '.exe')
  : join(base, channel.productName + '.app/Contents/MacOS', channel.productName)
const resources = windows
  ? join(base, 'resources')
  : join(base, channel.productName + '.app/Contents/Resources')
assert.equal(
  readFileSync(join(resources, 'app/dist/release-notes.md'), 'utf8'),
  readFileSync(`releases/v${channel.version}.md`, 'utf8'),
)
const profile = mkdtempSync(join(tmpdir(), 'resona-test-package-'))
let application
try {
  const ffmpeg = join(resources, 'bin', windows ? 'ffmpeg.exe' : 'ffmpeg')
  execFileSync(ffmpeg, ['-v', 'error', '-f', 'lavfi', '-i', 'sine=duration=0.1', '-f', 'null', '-'], {
    cwd: profile,
    env: windows ? { ...process.env, PATH: join(process.env.SystemRoot, 'System32') } : process.env,
  })
  const { Vault } = await tsImport('../desktop/vault.ts', import.meta.url)
  const vault = await Vault.open(join(profile, 'vault'), {}, undefined, profile)
  vault.settings({ ...vault.prefs, onboarded: true, modelsReviewed: true, uiLanguage: 'en' })
  writeFileSync(
    join(profile, 'installation.json'),
    JSON.stringify({ language: 'en', appVersion: channel.version }),
  )
  const env = { ...process.env }
  delete env.ELECTRON_RUN_AS_NODE
  application = await electron.launch({
    executablePath,
    args: ['--user-data-dir=' + profile],
    env,
    timeout: 45000,
  })
  const identity = await application.evaluate(({ app }) => ({
    version: app.getVersion(),
    name: app.getName(),
    packaged: app.isPackaged,
  }))
  assert.deepEqual(identity, { version: channel.version, name: channel.productName, packaged: true })
  const page = await application.firstWindow()
  await page.getByRole('button', { name: 'Settings', exact: true }).click()
  if (windows) {
    const window = await application.browserWindow(page)
    const handle = await window.evaluate((win) =>
      win.getNativeWindowHandle().readBigUInt64LE().toString(),
    )
    await window.dispose()
    execFileSync(
      'powershell.exe',
      ['-NoProfile', '-File', 'tests/windows-taskbar.ps1', handle, resources],
      { stdio: 'inherit', windowsHide: true },
    )
  }
  await page.getByRole('button', { name: 'Testing', exact: true }).click()
  await page.getByText('First launch and access', { exact: true }).waitFor()
  const state = await page.evaluate(() => window.resona.invoke({ op: 'snapshot' }))
  assert.equal(state.testBuild, true)
  console.log('Test package identity, release notes, native audio import and Testing panel passed')
} finally {
  await application?.close()
  rmSync(profile, { recursive: true, force: true })
}
