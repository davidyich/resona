import { createHash } from 'node:crypto'
import { cloudflareEndpoint, validLibrary } from './cloudflare-config.ts'
import { verifyBlob } from './github.ts'
import type { Head, SyncTransport } from './transport.ts'

const limit = 16 * 1024 * 1024
const objectId = /^[a-f0-9]{64}$/
const revision = /^[a-f0-9-]{36}$/

export class Cloudflare implements SyncTransport {
  private readonly origin: string
  private readonly path: string
  private serverIdentity?: string
  private readonly library: string
  private readonly token: string

  constructor(endpoint: string, library: string, token: string) {
    this.library = library
    this.token = token
    this.origin = cloudflareEndpoint(endpoint)
    if (!validLibrary(library))
      throw new Error('Укажите ID библиотеки: a–z, 0–9, дефис или подчёркивание, до 64 символов')
    if (!token.trim()) throw new Error('Укажите токен Cloudflare Worker')
    this.path = `/v1/libraries/${library}`
  }

  private async request(path: string, method = 'GET', body?: BodyInit) {
    let response: Response
    try {
      response = await fetch(this.origin + this.path + path, {
        method,
        body,
        redirect: 'error',
        signal: AbortSignal.timeout(60_000),
        headers: { Authorization: `Bearer ${this.token}`, 'Content-Type': 'application/octet-stream' },
      })
    } catch {
      throw new Error('Не удалось подключиться к Cloudflare Worker')
    }
    if (response.status === 401 || response.status === 403)
      throw new Error('Cloudflare Worker отклонил токен или ID библиотеки')
    if (!response.ok && response.status !== 409)
      throw new Error(`Cloudflare Worker: HTTP ${response.status}`)
    return response
  }

  private async metadata() {
    const response = await this.request('')
    if (!response.ok) throw new Error('Некорректный ответ Cloudflare Worker')
    const result = (await response.json()) as { protocol: number; identity: string; head: Head | null }
    if (
      result.protocol !== 1 ||
      !objectId.test(result.identity) ||
      (this.serverIdentity && result.identity !== this.serverIdentity) ||
      (result.head !== null &&
        (!result.head ||
          !revision.test(result.head.commit) ||
          !objectId.test(result.head.manifest ?? '')))
    )
      throw new Error('Некорректный ответ Cloudflare Worker')
    this.serverIdentity = result.identity
    return result.head
  }

  get identity() {
    if (!this.serverIdentity) throw new Error('Cloudflare connection is not verified')
    return (
      'cloudflare:' +
      createHash('sha256')
        .update(JSON.stringify([this.origin, this.library, this.serverIdentity]))
        .digest('hex')
    )
  }

  async verifyConnection() {
    await this.metadata()
  }

  async head(initialize: boolean): Promise<Head | undefined> {
    return (await this.metadata()) ?? (initialize ? { commit: '0', tree: '' } : undefined)
  }

  async readBlob(id: string) {
    if (!objectId.test(id)) throw new Error('Некорректный объект Cloudflare Worker')
    const response = await this.request(`/objects/${id}`)
    if (!response.ok || Number(response.headers.get('Content-Length')) > limit)
      throw new Error('Некорректный объект Cloudflare Worker')
    const reader = response.body?.getReader()
    if (!reader) throw new Error('Некорректный объект Cloudflare Worker')
    const chunks: Buffer[] = []
    let size = 0
    for (;;) {
      const { done, value } = await reader.read()
      if (done) break
      size += value.length
      if (size > limit) {
        await reader.cancel()
        throw new Error('Объект Cloudflare превышает 16 MiB')
      }
      chunks.push(Buffer.from(value))
    }
    const bytes = Buffer.concat(chunks)
    verifyBlob(id, bytes)
    return bytes
  }

  async writeBlob(bytes: Buffer) {
    if (bytes.length > limit) throw new Error('Объект Cloudflare превышает 16 MiB')
    const id = createHash('sha256').update(`blob ${bytes.length}\0`).update(bytes).digest('hex')
    const response = await this.request(`/objects/${id}`, 'PUT', new Uint8Array(bytes))
    if (!response.ok) throw new Error('Не удалось сохранить объект Cloudflare Worker')
    return id
  }

  async publish(head: Head, manifest: string, objects: string[]) {
    const response = await this.request(
      '/head',
      'PUT',
      JSON.stringify({
        expected: head.commit,
        manifest,
        objects,
      }),
    )
    if (response.status === 409) return false
    const saved = (await response.json()) as { revision: string }
    if (!saved || typeof saved.revision !== 'string' || !revision.test(saved.revision))
      throw new Error('Некорректный ответ Cloudflare Worker')
    return true
  }
}
