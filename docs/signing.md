# Signing builds

**English** · [Русский](signing.ru.md)

The regular `npm run pack` and `npm run dist` commands continue to produce a macOS app with a local ad-hoc signature and an unsigned Windows app. A certificate in Keychain or `CSC_*` environment variables alone does not change this behavior. Signing with an existing certificate requires the separate `scripts/sign-config.cjs` configuration and an explicit platform flag.

Supply certificates, private keys, PFX/P12 files, passwords, and Apple API keys through protected environment variables and files outside the repository. The examples below use placeholder identities and externally supplied certificate locations; do not put real secrets in commands, project files, or logs. This setup does not issue certificates or modify Keychain. Configuration validation works offline. A signed build contacts timestamp services; notarization, when enabled, contacts Apple.

## macOS: an existing Developer ID Application certificate

Build on macOS. You need a valid `Developer ID Application` certificate with its private key available. Check the identity locally:

```sh
security find-identity -v -p codesigning
```

If the certificate is already installed in an accessible Keychain, set `CSC_NAME` to the holder name and Team ID **without** the `Developer ID Application:` prefix. For example, use `Example Company (ABCDE12345)` for `Developer ID Application: Example Company (ABCDE12345)`. The Keychain must be unlocked in the build environment.

```sh
export CSC_NAME='Example Company (ABCDE12345)'
export RESONA_SIGN_MAC=1
npm run build
npx electron-builder --config scripts/sign-config.cjs --mac zip --arm64 --publish never
```

For an existing exported P12, also supply `CSC_LINK` with the file's absolute location and `CSC_KEY_PASSWORD` through a secret manager. `CSC_NAME` remains required to select the certificate unambiguously. `electron-builder` imports the P12 into a temporary Keychain and performs its standard cleanup.

```sh
# CSC_LINK and CSC_KEY_PASSWORD are injected by the secret manager.
```

The overlay enables `distribution`, hardened runtime, the existing entitlements from `assets/entitlements.plist`, signing of nested native binaries, and `forceCodeSigning`. The build fails if the certificate is unavailable. The local ad-hoc hook is skipped; `electron-builder` applies the final app signature.

## Notarization

Add `RESONA_NOTARIZE=1` to the signed macOS build and use **one** existing authentication method:

- `APPLE_KEYCHAIN_PROFILE`: a previously saved `notarytool` profile; `APPLE_KEYCHAIN` optionally specifies the Keychain containing it.
- `APPLE_API_KEY`: the absolute location of an existing `.p8` file; also supply `APPLE_API_KEY_ID` and `APPLE_API_ISSUER` for a team App Store Connect key.
- `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD`, `APPLE_TEAM_ID`: an existing account and an app-specific password.

Clear variables belonging to other authentication methods: the installed `electron-builder` selects Apple ID first, then an API key, then a Keychain profile. An incomplete set stops configuration loading.

Example using a previously saved profile:

```sh
export RESONA_SIGN_MAC=1
export RESONA_NOTARIZE=1
export CSC_NAME='Example Company (ABCDE12345)'
export APPLE_KEYCHAIN_PROFILE='resona-notary'
npm run build
npx electron-builder --config scripts/sign-config.cjs --mac zip --arm64 --publish never
```

`electron-builder` submits the signed app to Apple, waits for the result, and staples the ticket to the `.app` before packaging. `RESONA_NOTARIZE=0`, or omitting the flag, leaves notarization off. If `scripts/mac-dmg.mjs` is used afterward, it copies the finished `.app` with its ticket; this configuration does not separately notarize the DMG itself.

Check the result:

```sh
codesign --verify --deep --strict release/mac-arm64/Resona.app
codesign --display --verbose=4 release/mac-arm64/Resona.app
xcrun stapler validate release/mac-arm64/Resona.app
spctl --assess --type execute --verbose=4 release/mac-arm64/Resona.app
```

The `stapler` and Gatekeeper checks apply to a notarized build. Signature verification does not prove that the app runs on another computer.

## Windows: an existing PFX

Use a Windows environment with an available PFX containing its private key. Supply `WIN_CSC_LINK` and `WIN_CSC_KEY_PASSWORD` through the protected environment, then enable the overlay:

```powershell
$env:RESONA_SIGN_WIN = '1'
# WIN_CSC_LINK and WIN_CSC_KEY_PASSWORD are injected by the secret manager.
npm run build
npx electron-builder --config scripts/sign-config.cjs --win nsis --x64 --publish never
```

An empty password is accepted only when `WIN_CSC_KEY_PASSWORD=''` is explicitly supplied for an unprotected PFX. The configuration enables SHA-256 and signing for executables, additional `.dll`/`.node` files, and the NSIS installer. It uses the installed `electron-builder` default timestamp server; `forceCodeSigning` prevents a signing failure from producing an unsigned result. After building, check the main EXE and installer:

```powershell
Get-AuthenticodeSignature 'release\win-unpacked\Resona.exe' | Format-List Status,StatusMessage,SignerCertificate
Get-ChildItem release -Filter '*Setup*.exe' | Get-AuthenticodeSignature | Format-List Path,Status,SignerCertificate
```

## Local configuration validation without signing

The following command loads and validates the installed `electron-builder` schema. It does not build, sign, import certificates, or make network requests:

```sh
node <<'JS'
const { getConfig, validateConfiguration } = require('app-builder-lib/out/util/config/config')
const { DebugLogger } = require('builder-util')
;(async () => {
  for (const file of ['electron-builder.yml', 'scripts/sign-config.cjs']) {
    const config = await getConfig(process.cwd(), file)
    await validateConfiguration(config, new DebugLogger(false))
    console.log(file + ': valid')
  }
})().catch(error => { console.error(error.message); process.exitCode = 1 })
JS
```

To validate the signed variant, set its flags and environment variable names before running this command. Schema validation checks the configuration structure. Private-key availability, certificate-chain trust, and Apple authorization are confirmed only by a real build with the supplied credentials.
