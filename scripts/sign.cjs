const { execFileSync } = require('node:child_process')
const path = require('node:path')
module.exports = async ({ electronPlatformName, appOutDir, packager }) => {
  if (electronPlatformName !== 'darwin') return
  // Developer ID signing runs after afterPack. Never overwrite it with an ad-hoc signature.
  const identity = packager?.platformSpecificBuildOptions?.identity
  if (identity && identity !== '-') return
  const bundle = path.join(appOutDir, 'Resona.app')
  const sign = (file) =>
    execFileSync('codesign', [
      '--force',
      '--sign',
      '-',
      '--entitlements',
      'assets/entitlements.plist',
      file,
    ])
  for (const name of ['capture', 'keys', 'ffmpeg', 'libresona_audio.dylib'])
    sign(path.join(bundle, 'Contents/Resources/bin', name))
  const frameworks = path.join(bundle, 'Contents/Frameworks')
  for (const name of require('node:fs').readdirSync(frameworks))
    if (name.endsWith('.framework'))
      execFileSync('codesign', ['--force', '--sign', '-', path.join(frameworks, name)])
    else if (name.endsWith('.app')) sign(path.join(frameworks, name))
  sign(bundle)
  execFileSync('codesign', ['--verify', '--deep', '--strict', bundle])
}
