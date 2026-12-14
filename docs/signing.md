# Signing builds

**English** · [Русский](signing.ru.md)

Both `npm run pack` and `npm run dist` load `scripts/sign-config.cjs`. On macOS, only the unpacked development build can fall back to ad hoc signing automatically. By default, packaging a ZIP or DMG requires the same certificate for Resona and all its native helpers. Windows is unsigned until you enable signing for that platform. You can also opt in to an existing Developer ID Application certificate. A self-signed certificate keeps privacy permissions across updates. An ad hoc signature identifies one build. macOS can reject a previous privacy grant after an upgrade even with the same bundle ID. See [Apple TN3127](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements).

Supply certificates, private keys, PFX/P12 files, passwords, and Apple API keys through protected environment variables and files outside the repository. The examples below use placeholder identities and externally supplied certificate locations; do not put real secrets in commands, project files, or logs. This setup does not issue certificates or modify Keychain. Configuration validation works offline. A Developer ID build contacts timestamp services; notarization, when enabled, contacts Apple. The self-signed build path disables timestamping.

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

## macOS: self-signed certificate for stable permissions

For a short operational checklist, see [Local macOS signing](local-signing.md).

If you do not have a Developer ID Application certificate, sign every build with one self-signed Code Signing certificate. macOS associates privacy permissions (Screen & System Audio Recording, Microphone, Accessibility) with the app's designated requirement. An ad hoc signature pins that requirement to the build's cdhash, which changes on every release. A certificate-anchored requirement contains the certificate leaf hash instead, so it stays the same while you keep using the same certificate and private key. This keeps granted permissions across updates after users grant them once to the first build signed this way. It does not make Gatekeeper trust the app and does not enable native updating; the app stays unnotarized and updates remain manual.

Create the certificate once in Keychain Access: Certificate Assistant → **Create a Certificate…**, name `Resona Local Signing`, Identity Type **Self Signed Root**, Certificate Type **Code Signing**, and a validity period such as 3650 days. Export the certificate and private key as a password-protected `.p12` and keep it outside the repository. Do not regenerate the certificate or create a differently named identity for later releases. Users do not need to install the certificate.

Import the `.p12` into the build Keychain. For a local build the login Keychain is enough. Trust settings are not required for this path: the signing hook invokes `codesign`, which can sign with the private key while the certificate is untrusted. Check that the identity is listed; `(CSSMERR_TP_NOT_TRUSTED)` is expected:

```sh
security find-identity -p codesigning ~/Library/Keychains/login.keychain-db
```

The identity defaults to `Resona Local Signing`; override it with `CSC_NAME` if needed. On macOS, `npm run pack` and `npm run dist` use this identity automatically when it is present in the default Keychain or in `CSC_KEYCHAIN`. Set `RESONA_SIGN_MAC_LOCAL=1` to require it or `RESONA_SIGN_MAC_LOCAL=0` to keep an ad hoc build. The `afterPack` hook signs the app and nested code with `@electron/osx-sign`, disables timestamping because this identity is not Apple-issued, and leaves hardened runtime off because library validation requires a common Team ID.

```sh
export RESONA_SIGN_MAC_LOCAL=1
# export CSC_NAME='Resona Local Signing' # optional
npm run build
npx electron-builder --config scripts/sign-config.cjs --mac zip --arm64 --publish never
node scripts/mac-dmg.mjs
```

`RESONA_SIGN_MAC_LOCAL=1` cannot be combined with `RESONA_SIGN_MAC=1` or `RESONA_NOTARIZE=1`. Do not enable notarization for a self-signed identity. To use a certificate from a dedicated Keychain, set `CSC_KEYCHAIN` to its path.

The macOS job of the Desktop workflow requires the `RESONA_SIGNING_P12` (base64 of the `.p12`) and `RESONA_SIGNING_P12_PASSWORD` repository secrets. When present, it imports the identity into a temporary Keychain and signs the macOS package with it. Keep the `.p12` and password in the repository secrets, never in the repository. With the GitHub CLI, set them from the exported files as follows:

```sh
base64 < resona-local-signing.p12 | gh secret set RESONA_SIGNING_P12
gh secret set RESONA_SIGNING_P12_PASSWORD < resona-local-signing.password
```

The macOS job stops if either secret is missing. The default `Resona Local Signing` identity must match the public fingerprint in `scripts/local-signing.cjs`.

After changing from ad hoc to the self-signed identity, users must grant permissions once more: the old grants are tied to the old requirement. Later updates signed with the same certificate keep those grants. Keep the `.p12` and its password in a password manager; if they are lost or replaced, every permission must be granted again. Self-signed builds still require the manual installer path described under user-initiated updates.

## Notarization

Notarization requires a Developer ID Application certificate; builds signed with the self-signed identity cannot be notarized.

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
codesign --verify --deep --strict release/mac.noindex/mac-arm64/Resona.app
codesign --display --verbose=4 release/mac.noindex/mac-arm64/Resona.app
xcrun stapler validate release/mac.noindex/mac-arm64/Resona.app
spctl --assess --type execute --verbose=4 release/mac.noindex/mac-arm64/Resona.app
```

The `stapler` and Gatekeeper checks apply to a notarized build. Signature verification does not prove that the app runs on another computer.

## User-initiated macOS updates

The update dialog offers **Update and restart** after downloading only when the installed app has a valid Developer ID signature, Gatekeeper identifies it as **Notarized Developer ID**, its bundle ID is `run.devos.resona`, its bundle version matches the running version, and both the app and its parent directory are writable. Ad hoc and self-signed builds, unsigned Windows packages, renamed or symlinked Mac apps, and installations that need administrator access keep the manual installer route. Moving from an ad hoc or self-signed build to the first Developer ID build also requires a manual installation.

The downloaded DMG still passes the existing GitHub asset ID, exact filename, byte count and SHA-256 checks, including a second verification immediately before opening it. On an explicit Update and restart click, Resona mounts that image read-only without Finder, verifies the candidate app's complete code signature and Gatekeeper assessment, checks the exact target version and Team ID, and validates it against the installed app's designated signing requirement. An app from another publisher or an unexpected version cannot enter the native updater.

Resona makes a temporary ZIP from the verified app using `ditto`, keeps downloaded-file quarantine, unmounts the image, and writes a local JSON manifest with the ZIP's SHA-256 and size. Both manifest and ZIP use `file://` URLs; this flow opens no network listener. Electron's built-in `autoUpdater` / Squirrel.Mac validates and stages the signed app, then receives `quitAndInstall()` after Resona drains its work and allows its windows to close. Squirrel handles replacement and recovery; application code never writes to the installed bundle or changes its privileges. See [Electron's update guide](https://www.electronjs.org/docs/latest/tutorial/updates) and [autoUpdater](https://www.electronjs.org/docs/latest/api/auto-updater).

Recording, dictation, imports, processing, model transfers, encryption changes, cleanup and synchronization must finish before installation. Preparing an update blocks new work, including shortcuts and scheduled sync or summaries. The dialog asks the user to save changes in open windows before clicking; the update does not persist arbitrary unsaved UI drafts. Saved recordings, settings, credentials and models remain outside the application bundle. No update is installed on startup or by a timer. Squirrel staging starts only after the explicit click; a successfully staged update can also apply on the next normal application exit, as documented by Electron.

If trust, version, permissions, mounting or native preparation fails, Resona keeps the downloaded package and shows the manual installer action. It does not remove quarantine, bypass Gatekeeper, request elevation, loosen signature checks or run a custom replacement script. Windows continues to launch the visible installer or open the portable archive; no silent unsigned installer is introduced.

The current locally signed macOS and unsigned Windows packages cannot exercise the trusted native installation path. Isolated tests cover identity/version rejection, manual eligibility, read-only mounting arguments and cleanup, the local manifest's digest and size, native errors, and the drain-before-restart order with a mocked native updater. An end-to-end installation and rollback test still requires two real notarized Developer ID builds from the same publisher in a disposable test environment. A mocked `update-downloaded` event is not evidence that native replacement works on a signed release.

## Windows: an existing PFX

See [Windows signing](windows-signing.md) for the short checklist and certificate options. A self-signed certificate has the same SmartScreen warning as an unsigned build; use a publicly trusted certificate for releases.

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
