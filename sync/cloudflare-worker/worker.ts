// No plaintext archive interpretation here. Clients own encryption and merging.
// SQLite serializes the head CAS; R2 stores immutable, content-addressed blobs.
interface Storage {
  sql: { exec<T = Record<string, unknown>>(query: string, ...args: unknown[]): Iterable<T> }
  transactionSync<T>(callback: () => T): T
}
interface Env {
  LIBRARY_TOKENS: string
  LIBRARIES: {
    idFromName(name: string): { toString(): string }
    get(id: unknown): { fetch(request: Request): Promise<Response> }
  }
  BLOBS: {
    get(key: string): Promise<{ body: ReadableStream; size: number } | null>
    head(key: string): Promise<unknown | null>
    put(key: string, value: Uint8Array): Promise<unknown>
  }
}
const idPattern = /^[a-f0-9]{64}$/
const revisionPattern = /^(0|[a-f0-9-]{36})$/
const objectLimit = 16 * 1024 * 1024
const json = (value: unknown, status = 200) =>
  Response.json(value, {
    status,
    headers: { 'Cache-Control': 'no-store' },
  })
const fail = (status: number) => json({ error: status }, status)
const hex = (bytes: ArrayBuffer) =>
  [...new Uint8Array(bytes)].map((v) => v.toString(16).padStart(2, '0')).join('')
const digest = async (value: string) =>
  new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(value)))

async function authorized(request: Request, env: Env, library: string) {
  let tokens: Record<string, unknown>
  try {
    tokens = JSON.parse(env.LIBRARY_TOKENS)
  } catch {
    return false
  }
  const expected = tokens && Object.hasOwn(tokens, library) ? tokens[library] : undefined
  const provided = request.headers.get('Authorization')?.match(/^Bearer (\S+)$/)?.[1]
  if (typeof expected !== 'string' || expected.length < 32 || !provided || provided.length > 1024)
    return false
  const [a, b] = await Promise.all([digest(expected), digest(provided)])
  let different = 0
  for (let i = 0; i < a.length; i++) different |= a[i] ^ b[i]
  return different === 0
}

async function body(request: Request, limit: number) {
  if (Number(request.headers.get('Content-Length')) > limit) throw new RangeError()
  const reader = request.body?.getReader()
  if (!reader) return new Uint8Array()
  const chunks: Uint8Array[] = []
  let size = 0
  for (;;) {
    const { done, value } = await reader.read()
    if (done) break
    size += value.length
    if (size > limit) {
      await reader.cancel()
      throw new RangeError()
    }
    chunks.push(value)
  }
  const result = new Uint8Array(size)
  let offset = 0
  for (const chunk of chunks) {
    result.set(chunk, offset)
    offset += chunk.length
  }
  return result
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url)
    const match = url.pathname.match(
      /^\/v1\/libraries\/([a-z0-9][a-z0-9_-]{0,63})(?:\/(head|objects\/([a-f0-9]{64})))?$/,
    )
    if (!match || url.search) return fail(404)
    const [, library, route, object] = match
    // Authenticate before touching any storage or revealing whether a library exists.
    if (!(await authorized(request, env, library))) return fail(401)
    try {
      if (!route || route === 'head') {
        return await env.LIBRARIES.get(env.LIBRARIES.idFromName(library)).fetch(request)
      }
      const key = `${library}/${object}`
      if (request.method === 'GET') {
        const found = await env.BLOBS.get(key)
        if (!found) return fail(404)
        return new Response(found.body, {
          headers: {
            'Content-Type': 'application/octet-stream',
            'Content-Length': String(found.size),
            'Cache-Control': 'no-store',
            'X-Content-Type-Options': 'nosniff',
          },
        })
      }
      if (request.method === 'PUT') {
        const bytes = await body(request, objectLimit)
        const prefix = new TextEncoder().encode(`blob ${bytes.length}\0`)
        const input = new Uint8Array(prefix.length + bytes.length)
        input.set(prefix)
        input.set(bytes, prefix.length)
        if (hex(await crypto.subtle.digest('SHA-256', input)) !== object) return fail(400)
        // Every accepted write for this key has the same verified bytes.
        await env.BLOBS.put(key, bytes)
        return json({ id: object })
      }
      return fail(405)
    } catch (error) {
      return fail(error instanceof RangeError ? 413 : 500)
    }
  },
}

export class Library {
  constructor(
    private readonly ctx: { id: { toString(): string }; storage: Storage },
    private readonly env: Env,
  ) {
    ctx.storage.sql.exec(
      'CREATE TABLE IF NOT EXISTS head (id INTEGER PRIMARY KEY CHECK(id = 1), revision TEXT NOT NULL, manifest TEXT NOT NULL)',
    )
  }

  private head() {
    return [
      ...this.ctx.storage.sql.exec<{ revision: string; manifest: string }>(
        'SELECT revision, manifest FROM head WHERE id = 1',
      ),
    ][0]
  }

  async fetch(request: Request): Promise<Response> {
    const path = new URL(request.url).pathname
    const library = path.split('/')[3]
    // Defense in depth: no unauthenticated access through another Worker binding.
    if (!(await authorized(request, this.env, library))) return fail(401)
    if (this.env.LIBRARIES.idFromName(library).toString() !== this.ctx.id.toString()) return fail(403)
    if (request.method === 'GET' && !path.endsWith('/head')) {
      const current = this.head()
      return json({
        protocol: 1,
        identity: this.ctx.id.toString(),
        head: current
          ? {
              commit: current.revision,
              tree: '',
              manifest: current.manifest,
            }
          : null,
      })
    }
    if (request.method !== 'PUT' || !path.endsWith('/head')) return fail(405)
    let update: { expected: string; manifest: string; objects: string[] }
    try {
      update = JSON.parse(new TextDecoder().decode(await body(request, 1024 * 1024)))
    } catch (error) {
      return fail(error instanceof RangeError ? 413 : 400)
    }
    if (
      !update ||
      typeof update.expected !== 'string' ||
      !revisionPattern.test(update.expected) ||
      typeof update.manifest !== 'string' ||
      !idPattern.test(update.manifest) ||
      !Array.isArray(update.objects) ||
      update.objects.length > 10000 ||
      update.objects.some((id) => typeof id !== 'string' || !idPattern.test(id))
    )
      return fail(400)
    if ((this.head()?.revision ?? '0') !== update.expected) return fail(409)
    // Check staged objects before CAS. Async R2 checks may interleave; compare again
    // inside the transaction, with no awaits between the comparison and write.
    for (const id of new Set([update.manifest, ...update.objects])) {
      if (!(await this.env.BLOBS.head(`${library}/${id}`))) return fail(422)
    }
    return this.ctx.storage.transactionSync(() => {
      if ((this.head()?.revision ?? '0') !== update.expected) return fail(409)
      const revision = crypto.randomUUID()
      this.ctx.storage.sql.exec(
        'INSERT INTO head (id, revision, manifest) VALUES (1, ?, ?) ON CONFLICT(id) DO UPDATE SET revision = excluded.revision, manifest = excluded.manifest',
        revision,
        update.manifest,
      )
      return json({ revision })
    })
  }
}
