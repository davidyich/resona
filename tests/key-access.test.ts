import test from 'node:test'
import assert from 'node:assert/strict'
import { keyPrivacyPane, keyProbeIssue } from '../desktop/key-access'

test('only a complete native refusal identifies the permission that can be repaired', () => {
  assert.equal(keyProbeIssue('ready\r\n', 0), undefined)
  assert.equal(keyProbeIssue('denied accessibility\n', 2), 'accessibility')
  assert.equal(keyProbeIssue('denied input\n', 2), 'input')
  assert.equal(keyProbeIssue('denied failed\n', 2), 'failed')
  assert.equal(keyProbeIssue('', 'ENOENT'), 'failed')
  assert.equal(keyProbeIssue('denied accessibility\n', null), 'failed')
  assert.equal(keyProbeIssue('denied input\nready\n', 2), 'failed')
  assert.equal(keyProbeIssue('ready\n', 1), 'failed')
})

test('the device-control label is specific to the matching macOS privacy pane', () => {
  assert.equal(keyPrivacyPane('26.6.1'), 'accessibility')
  assert.equal(keyPrivacyPane('27.0.1'), 'device')
  assert.equal(keyPrivacyPane('27.2'), 'device')
  assert.equal(keyPrivacyPane('27.3.0'), 'privacy')
})
