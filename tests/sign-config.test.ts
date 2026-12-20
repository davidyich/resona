import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const config = require('../scripts/sign-config.cjs')
const { shouldSignLocally } = require('../scripts/local-signing.cjs')

const keys = [
  'RESONA_TEST_BUILD',
  'RESONA_TEST_VERSION',
  'RESONA_SIGN_MAC',
  'RESONA_SIGN_MAC_LOCAL',
  'RESONA_SIGN_WIN',
  'RESONA_NOTARIZE',
  'CSC_NAME',
  'CSC_LINK',
  'CSC_KEYCHAIN',
  'WIN_CSC_LINK',
  'WIN_CSC_KEY_PASSWORD',
  'APPLE_ID',
  'APPLE_APP_SPECIFIC_PASSWORD',
  'APPLE_TEAM_ID',
  'APPLE_API_KEY',
  'APPLE_API_KEY_ID',
  'APPLE_API_ISSUER',
  'APPLE_KEYCHAIN_PROFILE',
]

test('test packages have a distinct installer identity and launch icon, including prerelease versions', async () => {
  const channel = require('../scripts/build-channel.cjs')
  assert.equal(channel({}, '0.1.21').test, false)
  assert.equal(channel({}, '0.1.22-beta.1').test, true)
  assert.throws(() => channel({ RESONA_TEST_VERSION: '0.1.22' }))
  await withEnv({ RESONA_TEST_VERSION: '0.1.22-beta.1', RESONA_SIGN_MAC_LOCAL: '0' }, () => {
    const app = config()
    assert.equal(app.extraMetadata.version, '0.1.22-beta.1')
    assert.equal(app.appId, 'run.devos.resona.test')
  })
  await withEnv({ RESONA_TEST_BUILD: '1', RESONA_SIGN_MAC_LOCAL: '0' }, () => {
    const app = config()
    assert.equal(app.appId, 'run.devos.resona.test')
    assert.equal(app.extraMetadata.productName, 'Resona Test')
    assert.equal(app.extraMetadata.name, 'resona-test')
    assert.equal(app.mac.icon, 'dist/icon-test.png')
    assert.equal(app.win.icon, 'dist/icon-test.ico')
    assert.equal(app.win.appId, 'run.devos.resona.test.app')
    assert.equal(app.nsis.guid, '048ff94c-6dd2-5e0a-b716-76e78b2fd169')
  })
})

async function withEnv(values: Record<string, string>, run: () => void) {
  const saved = new Map(keys.map((key) => [key, process.env[key]]))
  try {
    for (const key of keys) delete process.env[key]
    Object.assign(process.env, values)
    await run()
  } finally {
    for (const [key, value] of saved) {
      if (value === undefined) delete process.env[key]
      else process.env[key] = value
    }
  }
}

test('a macOS distribution cannot silently fall back to ad hoc signing', () => {
  const zip = [{ name: 'zip' }]
  assert.equal(shouldSignLocally(zip, {}), true)
  assert.equal(shouldSignLocally(zip, { RESONA_SIGN_MAC_LOCAL: '' }), true)
  assert.equal(shouldSignLocally(zip, { RESONA_SIGN_MAC_LOCAL: '0' }), false)
  assert.equal(shouldSignLocally([{ name: 'dir' }], { RESONA_SIGN_MAC_LOCAL: '1' }), true)
})

test('local macOS signing delegates to the afterPack hook without electron-builder signing', async () => {
  await withEnv({ RESONA_SIGN_MAC_LOCAL: '1' }, () => {
    const loaded = config()
    assert.deepEqual(loaded.mac, { identity: null, notarize: false })
  })
})

test('local macOS signing cannot be combined with Developer ID signing or notarization', async () => {
  await withEnv({ RESONA_SIGN_MAC_LOCAL: '1', RESONA_SIGN_MAC: '1', CSC_NAME: 'Example' }, () => {
    assert.throws(() => config(), /not both/)
  })
  await withEnv({ RESONA_SIGN_MAC_LOCAL: '1', RESONA_NOTARIZE: '1' }, () => {
    assert.throws(() => config(), /notarization requires a Developer ID certificate/)
  })
})

test('explicitly disabling local macOS signing keeps the default overlay', async () => {
  await withEnv({ RESONA_SIGN_MAC_LOCAL: '0' }, () => {
    assert.equal(config().mac, undefined)
  })
})

test('Developer ID signing still requires a certificate name', async () => {
  await withEnv({ RESONA_SIGN_MAC: '1' }, () => {
    assert.throws(() => config(), /CSC_NAME/)
  })
})

test('Windows PFX signing requires the certificate and an explicit password', async () => {
  await withEnv(
    {
      RESONA_SIGN_MAC_LOCAL: '0',
      RESONA_SIGN_WIN: '1',
      WIN_CSC_LINK: 'C:/secure/resona.pfx',
      WIN_CSC_KEY_PASSWORD: 'secret',
    },
    () => {
      assert.deepEqual(config().win, {
        signExecutable: true,
        forceCodeSigning: true,
        signExts: ['.dll', '.node'],
        signtoolOptions: { signingHashAlgorithms: ['sha256'] },
      })
    },
  )
  await withEnv(
    { RESONA_SIGN_MAC_LOCAL: '0', RESONA_SIGN_WIN: '1', WIN_CSC_LINK: 'C:/secure/resona.pfx' },
    () => {
      assert.throws(() => config(), /WIN_CSC_KEY_PASSWORD/)
    },
  )
  await withEnv({ RESONA_SIGN_MAC_LOCAL: '0', RESONA_SIGN_WIN: '1' }, () => {
    assert.throws(() => config(), /WIN_CSC_LINK/)
  })
})
