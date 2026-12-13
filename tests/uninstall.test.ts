import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  existsSync,
  mkdtempSync,
  mkdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
  readFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { applicationCleanupTarget, modelCleanupTarget } from '../desktop/uninstall'

test('Model cleanup only accepts its cache and never the library or a replacement symlink', (t) => {
  const profile = mkdtempSync(join(tmpdir(), 'resona-uninstall-'))
  t.after(() => rmSync(profile, { recursive: true, force: true }))
  const vault = join(profile, 'vault')
  const models = join(profile, 'models')
  mkdirSync(vault)
  writeFileSync(join(vault, 'recording.box'), 'private recording')
  assert.equal(modelCleanupTarget(profile, models), models)
  assert.throws(() => modelCleanupTarget(profile, vault), /Invalid model directory/)
  assert.throws(() => modelCleanupTarget(profile, profile), /Invalid model directory/)
  assert.throws(
    () => modelCleanupTarget(profile, join(profile, '..', 'models')),
    /Invalid model directory/,
  )
  writeFileSync(models, 'unexpected file')
  assert.throws(() => modelCleanupTarget(profile, models), /Invalid model directory/)
  rmSync(models)
  symlinkSync(vault, models, process.platform === 'win32' ? 'junction' : 'dir')
  assert.throws(() => modelCleanupTarget(profile, models), /Invalid model directory/)
  assert.equal(readFileSync(join(vault, 'recording.box'), 'utf8'), 'private recording')
})

test('Application removal rejects development, alternate bundles and paths outside /Applications', () => {
  for (const executable of [
    '/Applications/Resona.app/Contents/MacOS/Resona',
    '/Applications/Other.app/Contents/MacOS/Other',
    '/private/tmp/Resona.app/Contents/MacOS/Resona',
    join(tmpdir(), 'Applications', 'Resona.app', 'Contents', 'MacOS', 'Resona'),
  ])
    assert.throws(
      () => applicationCleanupTarget(executable, '/private/tmp/profile', false),
      /installed in \/Applications/,
    )
  for (const executable of [
    '/Applications/Other.app/Contents/MacOS/Other',
    '/private/tmp/Resona.app/Contents/MacOS/Resona',
  ])
    assert.throws(
      () => applicationCleanupTarget(executable, '/private/tmp/profile', true),
      /installed in \/Applications/,
    )
})

test('Application removal protects library paths inside an installed bundle without modifying it', (t) => {
  const executable = '/Applications/Resona.app/Contents/MacOS/Resona'
  if (process.platform !== 'darwin' || !existsSync(executable))
    return t.skip('No installed macOS bundle')
  const profile = mkdtempSync(join(tmpdir(), 'resona-uninstall-'))
  t.after(() => rmSync(profile, { recursive: true, force: true }))
  assert.equal(applicationCleanupTarget(executable, profile, true), '/Applications/Resona.app')
  assert.throws(
    () => applicationCleanupTarget(executable, '/Applications/Resona.app/Contents/profile', true),
    /library must be outside/,
  )
  symlinkSync('/Applications/Resona.app/Contents', join(profile, 'vault'), 'dir')
  assert.throws(() => applicationCleanupTarget(executable, profile, true), /library must be outside/)
})
