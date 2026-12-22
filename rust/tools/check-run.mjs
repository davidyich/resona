// Read-only preflight for a public stable build. It never dispatches a workflow.
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const packages = new Map([
  ['windows-2025', 'Resona-Windows'],
  ['macos-15', 'Resona-macOS'],
])

export function checkRun({ platform, sha, version, currentRun, api }) {
  const name = packages.get(platform)
  if (!name) throw Error('Expected windows-2025 or macos-15')
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error('Expected a Rust stable version')
  const runs = api(
    `actions/workflows/desktop.yml/runs?event=workflow_dispatch&head_sha=${sha}&per_page=100`,
  ).workflow_runs
  for (const run of runs) {
    if (run.head_sha !== sha || String(run.id) === currentRun) continue
    // Inside Actions the concurrency group already serializes this platform.
    // A later queued request must never block the current one.
    if (
      !currentRun &&
      run.status !== 'completed' &&
      run.display_title === `Desktop ${version} · ${platform}`
    )
      return `Already requested: ${run.html_url}`
    if (run.conclusion !== 'success') continue
    const { artifacts } = api(`actions/runs/${run.id}/artifacts`)
    const pkg = artifacts.find((a) => a.name === name && !a.expired)
    if (pkg && Date.parse(pkg.expires_at) > Date.now() + 60 * 60 * 1000)
      return `Reuse run ${run.id} (${name}, expires ${pkg.expires_at}): ${run.html_url}`
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const platform = process.argv[2]
  const versionOf = (path) =>
    readFileSync(new URL(path, import.meta.url), 'utf8').match(/^version = "([^"]+)"$/m)?.[1]
  const version = versionOf('../desktop/Cargo.toml')
  if (
    !version ||
    version !== versionOf('../crates/cli/Cargo.toml') ||
    (process.env.RESONA_STABLE_VERSION && process.env.RESONA_STABLE_VERSION !== version)
  )
    throw Error('Rust stable version must match both desktop and CLI manifests')
  const sha = execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim()
  const reason = checkRun({
    platform,
    sha,
    version,
    currentRun: process.env.GITHUB_RUN_ID,
    api: (path) =>
      JSON.parse(
        execFileSync('gh', ['api', `repos/davidyich/resona/${path}`], {
          encoding: 'utf8',
          maxBuffer: 8 * 1024 * 1024,
        }),
      ),
  })
  if (reason) {
    console.error(reason)
    process.exitCode = 1
  } else console.log(`No reusable ${platform} package for ${version} at ${sha}. No build dispatched.`)
}
