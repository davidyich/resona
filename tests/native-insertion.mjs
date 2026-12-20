// Run on an interactive Windows desktop: node tests/native-insertion.mjs
import assert from 'node:assert/strict'
import { execFile, execFileSync } from 'node:child_process'
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve, sep } from 'node:path'
import { promisify } from 'node:util'
import { _electron as electron } from 'playwright'

if (process.platform !== 'win32') {
  console.log('Windows native insertion fixture skipped on this platform')
  process.exit(0)
}
const base = realpathSync(tmpdir())
const directory = mkdtempSync(join(base, 'resona-insertion-'))
let app
try {
  const vswhere = join(
    process.env['ProgramFiles(x86)'] ?? 'C:\\Program Files (x86)',
    'Microsoft Visual Studio',
    'Installer',
    'vswhere.exe',
  )
  const installation = execFileSync(
    vswhere,
    [
      '-latest',
      '-products',
      '*',
      '-requires',
      'Microsoft.VisualStudio.Component.VC.Tools.x86.x64',
      '-property',
      'installationPath',
    ],
    { encoding: 'utf8' },
  ).trim()
  assert.ok(installation, 'Install Visual Studio Build Tools with Desktop development with C++.')
  const quote = (value) => '"' + value.replaceAll('%', '%%') + '"'
  const executable = join(directory, 'insertion-test.exe')
  const args = [
    '/nologo',
    '/std:c++17',
    '/EHsc',
    '/MT',
    '/O2',
    '/utf-8',
    '/Fo:' + join(directory, 'insertion-test.obj'),
    '/Fd:' + join(directory, 'insertion-test.pdb'),
    resolve('tests/native-insertion.cpp'),
    '/Fe:' + executable,
    'user32.lib',
  ]
  const driver = join(directory, 'insertion-driver.exe')
  const driverArgs = args.map((value) =>
    value === resolve('tests/native-insertion.cpp')
      ? resolve('tests/native-insertion-driver.cpp')
      : value.replaceAll('insertion-test.', 'insertion-driver.'),
  )
  writeFileSync(
    join(directory, 'compile.cmd'),
    [
      '@echo off',
      `call ${quote(join(installation, 'VC', 'Auxiliary', 'Build', 'vcvars64.bat'))}`,
      'if errorlevel 1 exit /b 1',
      `cl.exe ${args.map(quote).join(' ')}`,
      'if errorlevel 1 exit /b 1',
      `cl.exe ${driverArgs.map(quote).join(' ')}`,
      'exit /b %errorlevel%',
      '',
    ].join('\r\n'),
  )
  execFileSync('cmd.exe', ['/d', '/c', join(directory, 'compile.cmd')], {
    cwd: directory,
    stdio: 'inherit',
    windowsHide: true,
  })
  execFileSync(executable, [], { stdio: 'inherit', windowsHide: true, timeout: 15000 })
  const fixture = join(directory, 'electron.cjs')
  writeFileSync(
    fixture,
    `const { app, BrowserWindow } = require('electron');
app.setPath('userData', ${JSON.stringify(join(directory, 'profile'))});
app.whenReady().then(async () => {
  const win = new BrowserWindow({ width: 580, height: 320, webPreferences: { contextIsolation: true } });
  await win.loadURL('data:text/html,' + encodeURIComponent('<!doctype html><title>Resona synthetic Electron insertion</title><textarea autofocus rows="8" cols="50"></textarea><script>window.changes=[];document.querySelector("textarea").addEventListener("input",e=>changes.push(e.target.value));<\/script>'));
});`,
  )
  const env = { ...process.env }
  delete env.ELECTRON_RUN_AS_NODE
  app = await electron.launch({ args: [fixture], env })
  const page = await app.firstWindow()
  await page.locator('textarea').waitFor()
  const recipient = await app.evaluate(({ BrowserWindow }) => ({
    pid: process.pid,
    hwnd: BrowserWindow.getAllWindows()[0].getNativeWindowHandle().readBigUInt64LE().toString(),
  }))
  for (const [mode, text] of [
    ['animated', 'Hello 🙂\nПривет.'],
    ['instant', 'Pasted 🙂 Привет. '.repeat(1000)],
  ]) {
    await page.locator('textarea').fill('')
    await app.evaluate(({ BrowserWindow }) => { BrowserWindow.getAllWindows()[0].show(); BrowserWindow.getAllWindows()[0].focus() })
    await page.locator('textarea').click()
    await page.evaluate(() => {
      window.changes = []
    })
    await promisify(execFile)(driver, [recipient.hwnd, String(recipient.pid), mode, text], {
      windowsHide: true,
      timeout: 10000,
    })
    assert.equal(await page.locator('textarea').inputValue(), text)
    const changes = await page.evaluate(() => window.changes)
    assert.equal(
      mode === 'instant' ? changes.length === 1 : changes.length > 3 && changes[0].length < text.length,
      true,
    )
  }
  console.log('Electron textarea accepted Unicode/newlines gradually and a single instant paste')
} finally {
  await app?.close()
  const target = realpathSync(directory)
  assert.ok(target.startsWith(base + sep) && target.startsWith(join(base, 'resona-insertion-')))
  rmSync(target, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 })
}
