# Local macOS signing

[Русский](local-signing.ru.md) · [All signing details](signing.md)

Day-to-day guide for the self-signed `Resona Local Signing` certificate. It keeps macOS privacy permissions (screen and system audio, microphone, accessibility) across updates without an Apple Developer ID. It does not make Gatekeeper trust the app and does not enable in-app updates.

## Build

Both commands use the certificate in your login Keychain. Without it, `npm run pack` can still produce an unpacked ad hoc development build. By default, `npm run dist` requires the certificate. The package and DMG checks verify the default certificate fingerprint on Resona and its native helpers.

```sh
npm run dist
node scripts/mac-dmg.mjs
```

| Variable | Effect |
| --- | --- |
| `RESONA_SIGN_MAC_LOCAL=1` | Require the self-signed identity; fail if it is missing |
| `RESONA_SIGN_MAC_LOCAL=0` | Disable local signing; produce an ad hoc build |
| `CSC_NAME` | Use another certificate name instead of `Resona Local Signing` |
| `CSC_KEYCHAIN` | Look for the identity in a specific Keychain file |

Do not combine local signing with `RESONA_SIGN_MAC=1` or `RESONA_NOTARIZE=1`.

## Certificate and backup

Keep these files outside the repository, for example in `~/Library/Application Support/Resona Signing/`:

- `ResonaLocalSigning.p12` — certificate and private key, protected by a password.
- `ResonaLocalSigning.password` — password for the `.p12`.
- `ResonaLocalSigning.crt` — public certificate.

Copy the `.p12` and its password to a password manager or offline backup. Never commit them.

Use the same certificate and private key for every release. Do not regenerate it or create another identity for the same app: macOS ties permissions to the certificate, and replacing it forces every user to grant permissions again.

The certificate is valid for 10 years. Renewal creates a new identity and therefore also resets permissions.

## New build Mac

Import the certificate into the login Keychain (unlock the Keychain first):

```sh
SIGN_DIR="$HOME/Library/Application Support/Resona Signing"
security import "$SIGN_DIR/ResonaLocalSigning.p12" \
  -k "$HOME/Library/Keychains/login.keychain-db" \
  -P "$(cat "$SIGN_DIR/ResonaLocalSigning.password")" \
  -T /usr/bin/codesign
```

Trust settings are not required. Check that the identity is visible; the warning marker is expected:

```sh
security find-identity -p codesigning "$HOME/Library/Keychains/login.keychain-db"
```

Expected line:

```text
"Resona Local Signing" (CSSMERR_TP_NOT_TRUSTED)
```

For a dedicated Keychain, import there and set `CSC_KEYCHAIN` to its path. The Keychain must be unlocked during the build.

## GitHub Actions

The `Desktop` workflow reads two repository secrets:

- `RESONA_SIGNING_P12` — base64 of the `.p12`.
- `RESONA_SIGNING_P12_PASSWORD` — the `.p12` password.

Set them from the backup files:

```sh
base64 < "$SIGN_DIR/ResonaLocalSigning.p12" | gh secret set RESONA_SIGNING_P12 -R owner/repo
gh secret set RESONA_SIGNING_P12_PASSWORD -R owner/repo < "$SIGN_DIR/ResonaLocalSigning.password"
```

The workflow imports the identity into a temporary Keychain, signs the app and removes the Keychain with the runner. The macOS job stops if either secret is missing.

The workflow signs as `Resona Local Signing`. If the certificate uses another name, update the `CSC_NAME` line in the workflow.

## Verify a signed build

```sh
APP=release/mac.noindex/mac-arm64/Resona.app
codesign --verify --deep --strict "$APP"
codesign -dv --verbose=4 "$APP" 2>&1 | grep -E 'Identifier=|Authority='
codesign -d -r- "$APP"
codesign -dv --verbose=4 "$APP/Contents/Resources/bin/capture" 2>&1 | grep 'Authority='
```

Expected `Authority=Resona Local Signing` for the app and helpers. The requirement must contain the same certificate leaf hash across releases:

```text
designated => identifier "run.devos.resona" and certificate leaf = H"…"
```

The default identity must match the public fingerprint in `scripts/local-signing.cjs`. A certificate with the same name and a different fingerprint fails verification.

## Limits

- Users grant permissions once to the first self-signed build; later builds with the same certificate keep them.
- Moving from the current ad hoc build to self-signed requires one more grant.
- Gatekeeper still reports an unidentified developer; users use **Open Anyway**.
- The in-app **Update and restart** still requires Developer ID and notarization. Updates use the manual DMG flow.
- Self-signed builds cannot be notarized. Hardened Runtime and timestamping are disabled for this path because the certificate has no Team ID and is not Apple-issued.
- Users do not need to install the certificate.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Build is unexpectedly ad hoc | Run `security find-identity -p codesigning`; if using a separate Keychain, set `CSC_KEYCHAIN`; check `CSC_NAME`; set `RESONA_SIGN_MAC_LOCAL=1` to make a missing identity an error |
| `No "Resona Local Signing" code signing identity found` | Import the `.p12`, check the Keychain is unlocked and the name matches |
| Users get permission prompts after an update | Compare the requirement hashes; both builds must use the same certificate, not ad hoc |
| Notarization fails | Self-signed certificates cannot be notarized; use a Developer ID certificate |
| CI reports missing signing secrets | Check both secrets and that the workflow change is pushed to the branch being built |

Implementation: [local-signing.cjs](../scripts/local-signing.cjs), [sign-config.cjs](../scripts/sign-config.cjs), [sign.cjs](../scripts/sign.cjs), [desktop.yml](../.github/workflows/desktop.yml).
