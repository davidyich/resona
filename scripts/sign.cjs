const { execFileSync } = require('node:child_process')
const fs = require('node:fs')
const path = require('node:path')
const {
  identityName,
  keychainArg,
  binaries,
  shouldSignLocally,
  verifyMacBundle,
} = require('./local-signing.cjs')

const entitlements = path.resolve(__dirname, '../assets/entitlements.plist')

module.exports = async ({ electronPlatformName, appOutDir, packager, targets = [] }) => {
  if (electronPlatformName !== 'darwin') return
  // Developer ID signing runs after afterPack. Never overwrite it with our local signature.
  const identity = packager?.platformSpecificBuildOptions?.identity
  if (identity && identity !== '-') return
  const bundle = path.join(appOutDir, packager.appInfo.productFilename + '.app')

  if (shouldSignLocally(targets)) {
    const localIdentity = identityName()
    const keychain = keychainArg()
    if (keychain && !fs.existsSync(keychain)) {
      throw new Error(`Signing keychain not found: ${keychain}`)
    }
    const found = execFileSync(
      '/usr/bin/security',
      ['find-identity', '-p', 'codesigning', ...(keychain ? [keychain] : [])],
      { encoding: 'utf8' },
    )
    if (!found.includes(`"${localIdentity}"`)) {
      throw new Error(
        `No "${localIdentity}" code signing identity found${keychain ? ` in ${keychain}` : ''}. Import the self-signed certificate and key as described in docs/signing.md`,
      )
    }
    const { signAsync } = require('@electron/osx-sign')
    const binariesPaths = binaries
      .map((name) => path.join(bundle, 'Contents/Resources/bin', name))
      .filter((file) => fs.existsSync(file))
    console.log(`Signing ${bundle} with local identity "${localIdentity}"`)
    await signAsync({
      app: bundle,
      platform: 'darwin',
      identity: localIdentity,
      identityValidation: false,
      keychain: keychain || undefined,
      // A self-signed identity has no Team ID, so hardened runtime would reject
      // Electron's frameworks during library validation.
      hardenedRuntime: false,
      binaries: binariesPaths,
      preAutoEntitlements: false,
      preEmbedProvisioningProfile: false,
      ignore: (file) =>
        file.endsWith('.kext') ||
        file.startsWith(path.join(bundle, 'Contents/PlugIns')) ||
        file.includes('/node_modules/puppeteer/.local-chromium') ||
        file.includes('/node_modules/playwright-firefox/.local-browsers') ||
        file.includes('/node_modules/playwright/.local-browsers'),
      optionsForFile: () => ({
        entitlements,
        hardenedRuntime: false,
        timestamp: 'none',
      }),
    })
    verifyMacBundle(bundle)
    return
  }

  const sign = (file) =>
    execFileSync('codesign', ['--force', '--sign', '-', '--entitlements', entitlements, file])
  for (const name of binaries) sign(path.join(bundle, 'Contents/Resources/bin', name))
  const frameworks = path.join(bundle, 'Contents/Frameworks')
  for (const name of fs.readdirSync(frameworks))
    if (name.endsWith('.framework'))
      execFileSync('codesign', ['--force', '--sign', '-', path.join(frameworks, name)])
    else if (name.endsWith('.app')) sign(path.join(frameworks, name))
  sign(bundle)
  execFileSync('codesign', ['--verify', '--deep', '--strict', bundle])
}
