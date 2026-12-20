// Publish already-tested private beta artifacts without rebuilding or promoting stable.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import buildChannel from './build-channel.cjs'

const repo = 'davidyich/resona-work'
const { version, test } = buildChannel()
assert.ok(test && /^\d+\.\d+\.\d+-beta\.[1-9]\d*$/.test(version), 'Expected a beta version')
const ids = (process.env.RESONA_TEST_RUNS ?? '').split(',')
assert.ok(
  ids.length === 2 && ids.every((id) => /^\d+$/.test(id)) && ids[0] !== ids[1],
  'Expected two distinct run IDs',
)
const gh = (...args) => execFileSync('gh', args, { encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 })
const api = (path) => JSON.parse(gh('api', `repos/${repo}/${path}`))
assert.equal(JSON.parse(gh('api', `repos/${repo}`)).private, true)
const runs = ids.map((id) => api(`actions/runs/${id}`))
for (const run of runs) {
  assert.equal(run.status, 'completed')
  assert.equal(run.conclusion, 'success')
  assert.equal(run.event, 'workflow_dispatch')
  assert.equal(run.path, '.github/workflows/desktop.yml')
  assert.equal(run.head_repository.full_name, repo)
  const jobs = api(`actions/runs/${run.id}/jobs`).jobs
  const build = jobs.find((job) => job.name === 'package')
  assert.equal(build?.conclusion, 'success')
  for (const name of ['Run npm run check', 'Run npm test', 'Run node tests/test-package.mjs'])
    assert.ok(
      build.steps.some((step) => step.name === name && step.conclusion === 'success'),
      name,
    )
}
const revision = runs[0].head_sha
assert.equal(runs[1].head_sha, revision, 'Packages must come from the same commit')
const tag = 'v' + version
const notes = gh(
  'api',
  '-H',
  'Accept: application/vnd.github.raw+json',
  `repos/${repo}/contents/releases/${tag}.md?ref=${revision}`,
)
const normalize = (text) => text.replaceAll('\r\n', '\n').trim()
assert.ok(notes.startsWith('## English') && notes.includes('## Русский'))
let release = JSON.parse(
  gh('release', 'view', tag, '--repo', repo, '--json', 'isDraft,isPrerelease,targetCommitish,body'),
)
assert.equal(release.isDraft, true, 'Refuse to replace an already published release')
assert.equal(release.isPrerelease, true)
assert.equal(release.targetCommitish, revision)
assert.equal(normalize(release.body), normalize(notes))

mkdirSync('.artifacts', { recursive: true })
const stage = mkdtempSync(resolve('.artifacts/test-publish-'))
try {
  for (const [index, name] of ['Resona-Windows', 'Resona-macOS'].entries()) {
    const artifact = api(`actions/runs/${ids[index]}/artifacts`).artifacts.find((a) => a.name === name)
    assert.ok(artifact && !artifact.expired, name)
    gh('run', 'download', ids[index], '--repo', repo, '--name', name, '--dir', stage)
  }
  const files = [
    `Resona-Test-${version}-mac-arm64.dmg`,
    `Resona-Test-${version}-mac-arm64.zip`,
    `Resona-Test-${version}-win-x64.zip`,
    `Resona-Test-Setup-${version}-win-x64.exe`,
  ].sort()
  assert.deepEqual(readdirSync(stage).sort(), files)
  for (const platform of ['mac-arm64', 'win-x64']) {
    const zip = join(stage, `Resona-Test-${version}-${platform}.zip`)
    const prefix =
      platform === 'mac-arm64' ? 'Resona Test.app/Contents/Resources/app' : 'Resona Test/resources/app'
    const extract = (path) => execFileSync('unzip', ['-p', zip, path], { encoding: 'utf8' })
    const manifest = JSON.parse(extract(prefix + '/package.json'))
    assert.equal(manifest.name, 'resona-test')
    assert.equal(manifest.version, version)
    assert.equal(normalize(extract(prefix + '/dist/release-notes.md')), normalize(notes))
  }
  const digest = (name) =>
    createHash('sha256')
      .update(readFileSync(join(stage, name)))
      .digest('hex')
  writeFileSync(
    join(stage, 'SHA256SUMS.txt'),
    files.map((name) => digest(name) + '  ' + name + '\n').join(''),
  )
  files.push('SHA256SUMS.txt')
  const expected = files.map((name) => ({
    name,
    size: readFileSync(join(stage, name)).length,
    digest: 'sha256:' + digest(name),
  }))
  const getRelease = () => api('releases').find((r) => r.tag_name === tag)
  const draft = getRelease()
  assert.ok(draft?.draft)
  assert.ok(
    draft.assets.every((a) => files.includes(a.name)),
    'Unexpected asset in draft',
  )
  for (const asset of expected) {
    const existing = draft.assets.find((a) => a.name === asset.name)
    if (existing) {
      assert.equal(existing.digest, asset.digest)
      assert.equal(existing.size, asset.size)
    } else gh('release', 'upload', tag, join(stage, asset.name), '--repo', repo)
  }
  function verifyAssets(current) {
    assert.equal(current.assets.length, expected.length)
    for (const asset of expected) {
      const actual = current.assets.find((a) => a.name === asset.name)
      assert.equal(actual?.state, 'uploaded')
      assert.equal(actual.size, asset.size)
      assert.equal(actual.digest, asset.digest)
    }
  }
  verifyAssets(getRelease())
  gh('release', 'edit', tag, '--repo', repo, '--draft=false', '--prerelease', '--latest=false')
  release = getRelease()
  assert.equal(release.draft, false)
  assert.equal(release.prerelease, true)
  assert.equal(release.target_commitish, revision)
  assert.equal(normalize(release.body), normalize(notes))
  verifyAssets(release)
  assert.equal(api(`git/ref/tags/${tag}`).object.sha, revision)
  console.log(JSON.stringify({ url: release.html_url, revision, assets: expected }, null, 2))
} finally {
  rmSync(stage, { recursive: true, force: true })
}
