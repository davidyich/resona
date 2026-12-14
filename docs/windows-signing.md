# Windows signing

[Русский](windows-signing.ru.md) · [All signing details](signing.md)

Windows does not tie microphone or input permissions to the application's signing identity the way macOS TCC does. Signing affects SmartScreen and the publisher shown by Windows, not whether Resona keeps its permissions after an update.

## Should the project sign?

- To keep microphone and input access across updates: **no**. Windows desktop apps share the system privacy switch, and the current unsigned package already works after updates.
- To remove the SmartScreen warning: **only with a publicly trusted certificate**. A self-signed certificate has the same SmartScreen warning as an unsigned file ([Microsoft documentation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)), and users would have to install your root certificate. Do not use a self-signed certificate for public releases.

Options for a trusted certificate:

- [SignPath Foundation](https://signpath.org/) — free code signing for eligible open-source projects. Requirements include no proprietary components, active maintenance, a public repository and builds from a supported CI system. Apply at [signpath.org/apply](https://signpath.org/apply); the project maintainer must complete the application and approval.
- A paid OV/EV code signing certificate, or Microsoft's paid Artifact Signing service (formerly Trusted Signing). EV certificates improve SmartScreen reputation faster; ordinary certificates build reputation over time.

## Sign with an existing PFX

The build supports an existing PFX through `scripts/sign-config.cjs`. On Windows, set:

```powershell
$env:RESONA_SIGN_WIN = '1'
$env:WIN_CSC_LINK = 'C:\secure\resona-codesign.pfx'
$env:WIN_CSC_KEY_PASSWORD = 'injected by the secret manager'
npm run build
npx electron-builder --config scripts/sign-config.cjs --win nsis --x64 --publish never
```

`WIN_CSC_LINK` also accepts a base64-encoded PFX. Keep an unprotected PFX empty-password case explicit:

```powershell
$env:WIN_CSC_KEY_PASSWORD = ''
```

The overlay signs the main executable, additional `.dll`/`.node` files, helper executables and the NSIS installer, and fails the build if signing fails.

## GitHub Actions

The `Desktop` workflow reads two optional repository secrets:

- `WIN_CSC_LINK` — base64 of the `.pfx`.
- `WIN_CSC_KEY_PASSWORD` — the `.pfx` password.

Set them from the certificate files:

```sh
base64 < resona-codesign.pfx | gh secret set WIN_CSC_LINK -R owner/repo
gh secret set WIN_CSC_KEY_PASSWORD -R owner/repo < resona-codesign-password.txt
```

When `WIN_CSC_LINK` is present, the workflow signs the unpacked app, the installer and the executables in the portable ZIP. Without it, it produces unsigned packages, as today.

## Verify the signature

On Windows:

```powershell
Get-AuthenticodeSignature 'release\win-unpacked\Resona.exe' | Format-List Status,StatusMessage,SignerCertificate
Get-ChildItem 'release\win-unpacked\resources\bin\*.exe' | Get-AuthenticodeSignature | Format-List Path,Status,SignerCertificate
Get-ChildItem release -Filter 'Resona-Setup-*.exe' | Get-AuthenticodeSignature | Format-List Path,Status,SignerCertificate
```

Expected: `Status` is `Valid`, and `SignerCertificate` names your publisher. Without a trusted certificate, `Status` is not valid or SmartScreen still warns.

Do not commit PFX files or passwords. Keep backups outside the repository and in the repository secrets used for releases.
