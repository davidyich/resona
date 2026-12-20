import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync, readFileSync, readdirSync, writeFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { LibraryStorage } from '../desktop/library-storage'
const safe = {
  isAsyncEncryptionAvailable: async () => true,
  encryptStringAsync: async (s: string) => Buffer.from(s).reverse(),
  decryptStringAsync: async (b: Buffer) => ({
    result: Buffer.from(b).reverse().toString(),
    shouldReEncrypt: false,
  }),
}
test('Test unlock survives reopening and expires when the recovery password changes', async (t) => {
  const base = mkdtempSync(join(tmpdir(), 'resona-cache-'))
  t.after(() => rmSync(base, { recursive: true, force: true }))
  const root = join(base, 'library'),
    profile = join(base, 'test')
  const original = await LibraryStorage.open(root, safe)
  original.write('settings', Buffer.from('{}'))
  await original.setEncryption(true)
  await original.useArchivePassword('first password')
  await LibraryStorage.openTest(root, profile, safe, 'first password', true)
  assert.ok(await LibraryStorage.rememberedTestKey(root, profile, safe))
  await assert.rejects(LibraryStorage.openTest(root, profile, safe, 'wrong password', true))
  assert.ok(await LibraryStorage.rememberedTestKey(root, profile, safe))
  await original.useArchivePassword('second password')
  assert.equal(await LibraryStorage.rememberedTestKey(root, profile, safe), undefined)
})

test('Original Test unlock is profile-local, read-only on the source and survives an update', async (t) => {
  const base = mkdtempSync(join(tmpdir(), 'resona-cache-'))
  t.after(() => rmSync(base, { recursive: true, force: true }))
  const root = join(base, 'source'),
    profile = join(base, 'test'),
    other = join(base, 'other')
  const original = await LibraryStorage.open(root, safe)
  original.write('settings', Buffer.from('{}'))
  await original.setEncryption(true)
  const password = original.recoveryPassword()
  const master = readFileSync(join(root, 'master.key'))
  const testSafe = {
    isAsyncEncryptionAvailable: async () => true,
    encryptStringAsync: async (s: string) =>
      Buffer.concat([Buffer.from('test:'), Buffer.from(s).reverse()]),
    decryptStringAsync: async (data: Buffer) => {
      if (!data.subarray(0, 5).equals(Buffer.from('test:'))) throw Error('wrong OS profile')
      return { result: Buffer.from(data.subarray(5)).reverse().toString(), shouldReEncrypt: false }
    },
  }
  await assert.rejects(LibraryStorage.openTest(root, profile, testSafe))
  const first = await LibraryStorage.openTest(root, profile, testSafe, password, true)
  assert.throws(() => first.write('settings', Buffer.from('x')))
  assert.equal(first.protection, 'system')
  assert.equal(await LibraryStorage.rememberedTestKey(root, other, testSafe), undefined)
  const files = readdirSync(join(profile, 'unlocks'))
  assert.equal(files.length, 1)
  const cache = join(profile, 'unlocks', files[0])
  assert(!readFileSync(cache).includes(password))
  const full = await LibraryStorage.openTest(root, profile, testSafe)
  assert.equal(full.read('settings').toString(), '{}')
  await full.useArchivePassword('archive password')
  const fresh = await LibraryStorage.openTest(root, profile, testSafe)
  assert.equal(fresh.recoveryPassword(), 'archive password')
  assert(readFileSync(join(root, 'master.key')).equals(master))
  assert.equal((await LibraryStorage.open(root, safe)).recoveryPassword(), 'archive password')
  writeFileSync(cache, 'corrupt')
  await assert.rejects(LibraryStorage.openTest(root, profile, testSafe))
  await LibraryStorage.openTest(root, profile, testSafe, 'archive password')
  assert(!readFileSync(cache).includes('archive password'))
})

test('An unavailable key store never creates a plaintext Test unlock', async (t) => {
  const base = mkdtempSync(join(tmpdir(), 'resona-cache-'))
  t.after(() => rmSync(base, { recursive: true, force: true }))
  const root = join(base, 'source'),
    profile = join(base, 'test')
  const original = await LibraryStorage.open(root, safe)
  original.write('settings', Buffer.from('{}'))
  await original.setEncryption(true)
  const denied = { ...safe, isAsyncEncryptionAvailable: async () => false }
  const manual = await LibraryStorage.openTest(root, profile, denied, original.recoveryPassword(), true)
  assert.equal(manual.protection, 'recovered')
  assert.equal(existsSync(join(profile, 'unlocks')), false)
})
