const path = require('node:path')
const { hasLocalIdentity, binaries } = require('./local-signing.cjs')

// Explicit release overlay. Requiring/validating this file never signs or contacts a service.
module.exports = () => {
  const enabled = (name) => {
    const value = process.env[name]
    if (value && value !== '0' && value !== '1') throw new Error(`${name} must be 0 or 1`)
    return value === '1'
  }
  const mac = enabled('RESONA_SIGN_MAC')
  const win = enabled('RESONA_SIGN_WIN')
  const notarize = enabled('RESONA_NOTARIZE')
  const localFlag = process.env.RESONA_SIGN_MAC_LOCAL
  const local =
    enabled('RESONA_SIGN_MAC_LOCAL') ||
    (localFlag === undefined &&
      process.platform === 'darwin' &&
      !mac &&
      !notarize &&
      hasLocalIdentity())
  if (local && mac)
    throw new Error(
      'Use either RESONA_SIGN_MAC=1 (Developer ID) or RESONA_SIGN_MAC_LOCAL=1 (self-signed), not both',
    )
  if (local && notarize)
    throw new Error(
      'RESONA_NOTARIZE cannot be combined with RESONA_SIGN_MAC_LOCAL=1; notarization requires a Developer ID certificate',
    )
  if (notarize && !mac) throw new Error('RESONA_NOTARIZE requires RESONA_SIGN_MAC=1')
  const config = { extends: path.resolve(__dirname, '../electron-builder.yml') }
  // Keep unpacked test apps out of Spotlight and reuse one staging directory.
  if (process.platform === 'darwin' && !win) config.directories = { output: 'release/mac.noindex' }
  if (local) {
    const identity = process.env.CSC_NAME?.trim() || 'Resona Local Signing'
    if (identity.startsWith('Developer ID Application:')) {
      throw new Error(
        'CSC_NAME must omit the "Developer ID Application:" prefix (electron-builder selects that certificate type)',
      )
    }
    // scripts/sign.cjs signs with the self-signed identity in afterPack.
    // Keep electron-builder from looking for a trusted Keychain identity.
    config.mac = { identity: null, notarize: false }
  }
  if (mac) {
    const identity = process.env.CSC_NAME?.trim()
    if (!identity || identity === '-') {
      throw new Error(
        'RESONA_SIGN_MAC requires CSC_NAME for an existing Developer ID Application certificate; use RESONA_SIGN_MAC_LOCAL=1 for a self-signed certificate',
      )
    }
    if (identity.startsWith('Developer ID Application:')) {
      throw new Error(
        'CSC_NAME must omit the "Developer ID Application:" prefix (electron-builder selects that certificate type)',
      )
    }
    if (notarize) {
      // Match the credential priority of the installed electron-builder.
      if (process.env.APPLE_ID || process.env.APPLE_APP_SPECIFIC_PASSWORD) {
        if (
          !process.env.APPLE_ID ||
          !process.env.APPLE_APP_SPECIFIC_PASSWORD ||
          !process.env.APPLE_TEAM_ID
        )
          throw new Error(
            'Notarization requires APPLE_ID, APPLE_APP_SPECIFIC_PASSWORD and APPLE_TEAM_ID',
          )
      } else if (
        process.env.APPLE_API_KEY ||
        process.env.APPLE_API_KEY_ID ||
        process.env.APPLE_API_ISSUER
      ) {
        if (
          !process.env.APPLE_API_KEY ||
          !process.env.APPLE_API_KEY_ID ||
          !process.env.APPLE_API_ISSUER
        )
          throw new Error('Notarization requires APPLE_API_KEY, APPLE_API_KEY_ID and APPLE_API_ISSUER')
      } else if (!process.env.APPLE_KEYCHAIN_PROFILE) {
        throw new Error(
          'Notarization requires an existing APPLE_KEYCHAIN_PROFILE or complete Apple credentials',
        )
      }
    }
    config.mac = {
      identity,
      type: 'distribution',
      forceCodeSigning: true,
      hardenedRuntime: true,
      entitlements: 'assets/entitlements.plist',
      entitlementsInherit: 'assets/entitlements.plist',
      binaries: binaries.map((name) => `Contents/Resources/bin/${name}`),
      notarize,
    }
  }
  if (win) {
    if (!process.env.WIN_CSC_LINK)
      throw new Error('RESONA_SIGN_WIN requires WIN_CSC_LINK for an existing PFX certificate')
    if (process.env.WIN_CSC_KEY_PASSWORD === undefined)
      throw new Error(
        'RESONA_SIGN_WIN requires WIN_CSC_KEY_PASSWORD (set it to an empty string only for an unprotected PFX)',
      )
    config.win = {
      signExecutable: true,
      forceCodeSigning: true,
      signExts: ['.dll', '.node'],
      signtoolOptions: { signingHashAlgorithms: ['sha256'] },
    }
  }
  const channel = require('./build-channel.cjs')()
  if (channel.test) {
    const { name, productName, appId, icon } = channel
    Object.assign(config, {
      productName,
      appId,
      extraMetadata: { name, productName, version: channel.version },
      directories: { output: channel.output },
      mac: { ...config.mac, icon: icon + '.png' },
      win: { ...config.win, icon: icon + '.ico', appId: 'run.devos.resona.test.app' },
      // Keep the original Test uninstall key and update directory when the
      // Windows shell ID changes. This is the GUID used through 0.2.1-beta.3.
      nsis: { guid: '048ff94c-6dd2-5e0a-b716-76e78b2fd169' },
    })
  }
  return config
}
