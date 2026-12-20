const { execFileSync } = require('node:child_process')
const { join } = require('node:path')

const defaultIdentity = 'Resona Local Signing'
// Public certificate fingerprint in the designated requirement, not a signing key.
const releaseCertificate = 'B4912281964FA8E4BC85EF2F00C408D9BC6DFF65'
const binaries = ['capture', 'keys', 'ffmpeg', 'libresona_audio.dylib', 'libresona_window.dylib']

function identityName(env = process.env) {
  return env.CSC_NAME?.trim() || defaultIdentity
}

function keychainArg(env = process.env) {
  return env.CSC_KEYCHAIN?.trim() || undefined
}

// Find identities without -v: an untrusted self-signed certificate is enough.
function hasLocalIdentity(env = process.env) {
  if (process.platform !== 'darwin') return false
  const keychain = keychainArg(env)
  try {
    const output = execFileSync(
      '/usr/bin/security',
      ['find-identity', '-p', 'codesigning', ...(keychain ? [keychain] : [])],
      { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] },
    )
    return output.includes(`"${identityName(env)}"`)
  } catch {
    return false
  }
}

// A developer can run an unpacked test app without a Keychain identity. Never
// silently downgrade an archive or installer to an ad hoc signature.
function shouldSignLocally(targets, env = process.env) {
  if (env.RESONA_SIGN_MAC_LOCAL === '0') return false
  if (env.RESONA_SIGN_MAC_LOCAL === '1') return true
  return targets.some((target) => target.name !== 'dir') || hasLocalIdentity(env)
}

function verifyMacBundle(bundle, env = process.env) {
  const pinned =
    env.RESONA_SIGN_MAC !== '1' &&
    env.RESONA_SIGN_MAC_LOCAL !== '0' &&
    identityName(env) === defaultIdentity
  const leaf = `certificate leaf = H"${releaseCertificate}"`
  const { appId } = require('./build-channel.cjs')(env)
  const requirement = pinned ? [`-R=identifier "${appId}" and ${leaf}`] : []
  execFileSync('/usr/bin/codesign', ['--verify', '--deep', '--strict', ...requirement, bundle])
  if (pinned) {
    for (const name of binaries) {
      execFileSync('/usr/bin/codesign', [
        '--verify',
        '--strict',
        `-R=${leaf}`,
        join(bundle, 'Contents/Resources/bin', name),
      ])
    }
  }
}

module.exports = {
  defaultIdentity,
  identityName,
  keychainArg,
  hasLocalIdentity,
  binaries,
  shouldSignLocally,
  verifyMacBundle,
}
