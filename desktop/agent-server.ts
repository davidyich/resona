import { randomBytes } from 'node:crypto'
import { chmodSync, rmSync, writeFileSync } from 'node:fs'
import { createServer, type Socket } from 'node:net'
import { join } from 'node:path'
import { topicEnabled } from './objects'
import type { Vault } from './vault'
import type { LibraryIndex } from './retrieval'

// Only a local socket. A new endpoint and capability are created on each enable.
export function serveLibrary(
  profile: string,
  vault: Vault,
  index: LibraryIndex,
  fail: (error: Error) => void,
) {
  const id = randomBytes(12).toString('hex')
  const path =
    process.platform === 'win32' ? '\\\\.\\pipe\\resona-' + id : '/tmp/resona-' + id + '.sock'
  const token = randomBytes(32).toString('hex')
  const endpoint = join(profile, 'agent.json')
  const clients = new Set<Socket>()
  let closed = false
  function query(input: string) {
    const { auth, op, value, offset = 0, limit = 5 } = JSON.parse(input)
    const p = vault.prefs
    if (
      closed ||
      !p.cliEnabled ||
      !p.onboarded ||
      auth !== token ||
      typeof value !== 'string' ||
      value.length > 2000
    )
      throw Error()
    if (op === 'search' && Number.isInteger(limit)) {
      return { hits: index.search(vault.all(), p, value, Math.min(12, limit)) }
    }
    if (op !== 'get' || !Number.isSafeInteger(offset) || offset < 0) throw Error()
    const e = vault.get(value)
    if (e.kind === 'dictation' && !p.showDictations) throw Error()
    const objects = e.objects.filter((o) => topicEnabled(p, o))
    if (e.objectRecord && !objects.length) throw Error()
    const text = [
      e.notes,
      ...objects.map((o) => [o.title, o.description].filter(Boolean).join(' — ')),
      ...e.segments.map((s) => s.text),
    ]
      .filter(Boolean)
      .join('\n')
    return {
      id: e.id,
      title: e.title,
      kind: e.kind,
      createdAt: e.createdAt,
      text: text.slice(offset, offset + 4000),
      next: offset + 4000 < text.length ? offset + 4000 : null,
    }
  }
  const server = createServer((socket) => {
    clients.add(socket)
    socket.once('close', () => clients.delete(socket))
    socket.on('error', () => socket.destroy())
    socket.setTimeout(5000, () => socket.destroy())
    socket.setEncoding('utf8')
    let input = ''
    socket.on('data', function message(data) {
      input += data
      if (input.length > 10000) return socket.destroy()
      if (!input.includes('\n')) return
      socket.off('data', message)
      try {
        socket.end(JSON.stringify(query(input)) + '\n')
      } catch {
        socket.end('{"error":"Request refused or item unavailable"}\n')
      }
    })
  })
  server.maxConnections = 8
  function stop() {
    if (closed) return
    closed = true
    for (const socket of clients) socket.destroy()
    server.close()
    try {
      rmSync(endpoint, { force: true })
    } catch {
      /* Stale capabilities cannot be reused. */
    }
  }
  function failed(error: Error) {
    stop()
    fail(error)
  }
  server.on('error', failed)
  server.listen(path, () => {
    if (closed) {
      server.close()
      return
    }
    try {
      if (process.platform !== 'win32') chmodSync(path, 0o600)
      rmSync(endpoint, { force: true })
      writeFileSync(endpoint, JSON.stringify({ path, token }), { flag: 'wx', mode: 0o600 })
    } catch (error) {
      failed(error as Error)
    }
  })
  return stop
}
