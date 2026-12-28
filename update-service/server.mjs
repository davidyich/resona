import { createServer } from 'node:http'
import { DatabaseSync } from 'node:sqlite'

const releases = 'https://api.github.com/repos/davidyich/resona/releases?per_page=100'
const today = () => new Date().toISOString().slice(0, 10)

// Ignore the parallel Electron feed, drafts, prereleases and noncanonical tags.
export function latestVersion(items) {
  let latest
  for (const { tag_name: tag, draft, prerelease } of items) {
    if (draft !== false || prerelease !== false || typeof tag !== 'string') continue
    const match = /^rust-v(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})$/.exec(tag)
    if (!match) continue
    const version = match.slice(1).map(Number)
    const different = version.findIndex((part, i) => part !== latest?.[i])
    if (!latest || (different !== -1 && version[different] > latest[different])) latest = version
  }
  if (!latest) throw new Error('No stable release')
  return latest.join('.')
}

// Only the upstream result is cached. Incoming headers never leave this server.
export function releaseFeed(db, fetchFeed = fetch, now = Date.now) {
  db.exec('CREATE TABLE IF NOT EXISTS stable(id INTEGER PRIMARY KEY CHECK(id=1), version TEXT, checked INTEGER)')
  let saved = db.prepare('SELECT version, checked FROM stable').get()
  const save = db.prepare('INSERT OR REPLACE INTO stable VALUES (1, ?, ?)')
  let pending
  let refresh = saved ? saved.checked + 300_000 : 0
  return async () => {
    if (now() >= refresh) {
      refresh = now() + 300_000
      pending = fetchFeed(releases, {
        headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'Resona' },
        redirect: 'error',
        signal: AbortSignal.timeout(3500),
      }).then(async response => {
        if (!response.ok) throw new Error('Release feed unavailable')
        const version = latestVersion(await response.json())
        saved = { version, checked: now() }
        save.run(version, saved.checked)
      }).catch(() => {
        refresh = now() + 60_000
      })
    }
    await pending
    if (!saved || now() - saved.checked > 86_400_000) throw new Error('No recent release')
    return saved.version
  }
}

export function counter(db) {
  db.exec(`
    PRAGMA busy_timeout = 2000;
    CREATE TABLE IF NOT EXISTS daily(day TEXT PRIMARY KEY, installations INTEGER NOT NULL);
  `)
  const increment = db.prepare(`INSERT INTO daily VALUES (?, 1)
    ON CONFLICT(day) DO UPDATE SET installations = installations + 1`)
  return day => increment.run(day)
}

export function service(db, latest = releaseFeed(db), date = today) {
  const count = counter(db)
  return createServer(async (req, res) => {
    res.setHeader('Cache-Control', 'no-store')
    if (req.method !== 'GET' || req.url !== '/v1/latest') {
      res.writeHead(404).end()
      return
    }
    let version
    try {
      version = await latest()
    } catch {
      res.writeHead(503).end()
      return
    }
    try {
      if (req.headers['x-resona-daily'] === '1') count(date())
    } catch {
      // A full disk must not prevent clients from checking the version.
      console.error('Could not update daily count')
    }
    res.writeHead(200, { 'Content-Type': 'text/plain; charset=utf-8' }).end(version)
  })
}

if (import.meta.main) {
  const path = process.env.RESONA_STATS_DB || 'updates.sqlite'
  if (process.argv[2] === 'report') {
    const db = new DatabaseSync(path, { readOnly: true })
    console.table(db.prepare('SELECT day, installations FROM daily ORDER BY day DESC LIMIT 30').all())
    db.close()
  } else {
    const db = new DatabaseSync(path)
    const server = service(db)
    server.listen(Number(process.env.PORT || 8787), process.env.HOST || '127.0.0.1')
  }
}
