import assert from 'node:assert/strict'
import { once } from 'node:events'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test } from 'node:test'
import { counter, latestVersion, releaseFeed, service } from './server.mjs'

const release = tag_name => ({ tag_name, draft: false, prerelease: false })
const day = '2026-12-27'
const totals = db => db.prepare('SELECT day, installations FROM daily ORDER BY day')
  .all().map(row => [row.day, row.installations])

test('only canonical stable Rust releases count, in numeric order', () => {
  const ignored = [release('v99.0.0'), release('rust-v1.2.3-beta.1'), release('rust-v01.2.3'),
    { ...release('rust-v3.0.0'), draft: true }, { ...release('rust-v3.0.1'), prerelease: true }]
  assert.throws(() => latestVersion(ignored))
  assert.equal(latestVersion([...ignored, release('rust-v0.3.10'), release('rust-v0.3.9')]), '0.3.10')
})

test('only the common daily flag counts, even when parallel checks share a feed lookup', async t => {
  const db = new DatabaseSync(':memory:')
  let upstream = 0
  let current = day
  let clock = 0
  const feed = releaseFeed(db, async (url, opts) => {
    upstream++
    assert.equal(url, 'https://api.github.com/repos/davidyich/resona/releases?per_page=100')
    assert.deepEqual(opts.headers, { Accept: 'application/vnd.github+json', 'User-Agent': 'Resona' })
    return Response.json([release('rust-v0.3.' + upstream)])
  }, () => clock)
  const server = service(db, feed, () => current).listen(0, '127.0.0.1')
  t.after(() => { server.close(); db.close() })
  await once(server, 'listening')
  const origin = 'http://127.0.0.1:' + server.address().port
  const check = async value => {
    const reply = await fetch(origin + '/v1/latest', {
      headers: value ? { 'X-Resona-Daily': value } : {},
    })
    assert.equal(reply.status, 200)
    assert.equal(reply.headers.get('cache-control'), 'no-store')
    return reply.text()
  }
  for (const invalid of [null, '0', 'untrusted', day + '.' + 'a'.repeat(32)]) {
    assert.equal(await check(invalid), '0.3.1')
  }
  assert.deepEqual(totals(db), [])
  clock += 300_001
  const results = await Promise.all(Array.from({ length: 10 }, () => check('1')))
  assert.deepEqual([...new Set(results)], ['0.3.2'])
  assert.equal(upstream, 2)
  await check()
  assert.deepEqual(totals(db), [[day, 10]])
  current = '2026-12-28'
  await check('1')
  assert.deepEqual(totals(db), [[day, 10], [current, 1]])
  assert.deepEqual(db.prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")
    .all().map(row => row.name), ['daily', 'stable'])
  for (const path of ['/report', '/v1/latest?user=test']) {
    assert.equal((await fetch(origin + path)).status, 404)
  }
})

test('only date and total persist across service restarts', t => {
  const dir = mkdtempSync(join(tmpdir(), 'resona-count-'))
  t.after(() => rmSync(dir, { recursive: true }))
  for (let attempt = 0; attempt < 2; attempt++) {
    const db = new DatabaseSync(join(dir, 'counts.sqlite'))
    try {
      const count = counter(db)
      count(day)
      assert.deepEqual({ ...db.prepare('SELECT * FROM daily').get() }, { day, installations: attempt + 1 })
    } finally {
      db.close()
    }
  }
})

test('an upstream failure does not record a successful check', async t => {
  const db = new DatabaseSync(':memory:')
  const server = service(db, async () => { throw new Error('offline') }, () => day)
    .listen(0, '127.0.0.1')
  t.after(() => { server.close(); db.close() })
  await once(server, 'listening')
  const result = await fetch('http://127.0.0.1:' + server.address().port + '/v1/latest',
    { headers: { 'X-Resona-Daily': '1' } })
  assert.equal(result.status, 503)
  assert.deepEqual(totals(db), [])
})

test('GitHub outage after restart uses the last known release for at most a day', async t => {
  const db = new DatabaseSync(':memory:')
  t.after(() => db.close())
  let clock = 0
  const now = () => clock
  const feed = releaseFeed(db, async () => Response.json([release('rust-v0.3.4')]), now)
  assert.equal(await feed(), '0.3.4')
  clock += 3600_000
  const restarted = releaseFeed(db, async () => { throw new Error('offline') }, now)
  assert.equal(await restarted(), '0.3.4')
  clock += 86_400_000
  await assert.rejects(restarted(), /No recent release/)
})
