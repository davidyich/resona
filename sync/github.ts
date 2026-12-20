import { createHash } from 'node:crypto'
import type { Head, SyncTransport } from './transport.ts'
export type { Head } from './transport.ts'

const shaPattern = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/
const manifestPath = '.resona-sync-v1'
const gitFileLimit = 100 * 1024 * 1024

export const isSha = (value: unknown): value is string =>
  typeof value === 'string' && shaPattern.test(value)

export function verifyBlob(sha: string, bytes: Buffer): void {
  if (!isSha(sha)) throw new Error('Некорректная ссылка на объект Git')
  const algorithm = sha.length === 64 ? 'sha256' : 'sha1'
  const actual = createHash(algorithm).update(`blob ${bytes.length}\0`).update(bytes).digest('hex')
  if (actual !== sha) throw new Error('Хеш объекта Git не совпадает с его содержимым')
}

export class GitHubError extends Error {
  readonly status: number

  constructor(status: number) {
    super(`GitHub API: HTTP ${status}`)
    this.status = status
  }
}

interface Repository {
  id: number
  private: boolean
  visibility: string
  default_branch: string
  archived?: boolean
  disabled?: boolean
  permissions?: { push?: boolean }
}

export class GitHub implements SyncTransport {
  private repository?: Repository
  private readonly origin: string

  private readonly token: string

  constructor(repo: string, token: string) {
    this.token = token
    this.origin = `https://api.github.com/repos/${repo}`
  }

  private async request<T>(path: string, method = 'GET', data?: object): Promise<T> {
    if (method !== 'GET') await this.verifyPrivate()
    let response: Response
    try {
      response = await fetch(this.origin + path, {
        method,
        redirect: 'error',
        signal: AbortSignal.timeout(60_000),
        headers: {
          Accept: 'application/vnd.github+json',
          'Content-Type': 'application/json',
          Authorization: `Bearer ${this.token}`,
          'X-GitHub-Api-Version': '2022-11-28',
        },
        body: data === undefined ? undefined : JSON.stringify(data),
      })
    } catch {
      throw new Error('Не удалось подключиться к GitHub API')
    }
    if (!response.ok) throw new GitHubError(response.status)
    try {
      return (await response.json()) as T
    } catch {
      throw new Error('Некорректный ответ GitHub')
    }
  }

  async verifyPrivate(): Promise<void> {
    const repo = await this.request<Repository>('')
    if (repo.private !== true || repo.visibility !== 'private') {
      throw new Error('Для синхронизации нужен приватный репозиторий GitHub')
    }
    if (!Number.isSafeInteger(repo.id) || !repo.default_branch)
      throw new Error('Некорректный ответ GitHub')
    if (
      this.repository &&
      (repo.id !== this.repository.id || repo.default_branch !== this.repository.default_branch)
    ) {
      throw new Error('Репозиторий или его основная ветка изменились во время синхронизации')
    }
    this.repository = repo
  }

  async verifyConnection(): Promise<void> {
    await this.verifyPrivate()
  }

  get writeLimit(): string | undefined {
    if (this.repository?.archived) return 'Репозиторий архивирован, запись недоступна.'
    if (this.repository?.disabled) return 'GitHub отключил репозиторий, запись недоступна.'
    if (this.repository?.permissions?.push === false)
      return 'GitHub сообщает, что у аккаунта нет права на запись.'
  }

  get identity(): string {
    return String(this.repository!.id)
  }

  private get branchPath(): string {
    return this.repository!.default_branch.split('/').map(encodeURIComponent).join('/')
  }

  async head(initialize: boolean): Promise<Head | undefined> {
    let ref: { object: { sha: string } }
    try {
      ref = await this.request(`/git/ref/heads/${this.branchPath}`)
    } catch (error) {
      if (!(error instanceof GitHubError) || ![404, 409].includes(error.status)) throw error
      const branches = await this.request<unknown[]>('/branches?per_page=1')
      if (branches.length > 0) {
        ref = await this.request(`/git/ref/heads/${this.branchPath}`)
      } else {
        if (!initialize) return undefined
        try {
          await this.request('/contents/.resona-sync-init', 'PUT', {
            message: 'Initialize Resona sync',
            content: Buffer.from('Resona sync\n').toString('base64'),
          })
        } catch (initError) {
          if (!(initError instanceof GitHubError) || ![409, 422].includes(initError.status))
            throw initError
        }
        ref = await this.request(`/git/ref/heads/${this.branchPath}`)
      }
    }
    if (!isSha(ref.object.sha)) throw new Error('Некорректный ответ GitHub')
    const commit = await this.request<{ tree: { sha: string } }>(`/git/commits/${ref.object.sha}`)
    if (!isSha(commit.tree.sha)) throw new Error('Некорректный ответ GitHub')
    const tree = await this.request<{
      tree: { path: string; type: string; sha: string }[]
      truncated: boolean
    }>(`/git/trees/${commit.tree.sha}`)
    if (tree.truncated) throw new Error('GitHub вернул неполное дерево репозитория')
    const manifest = tree.tree.find((entry) => entry.path === manifestPath)
    if (manifest && (manifest.type !== 'blob' || !isSha(manifest.sha))) {
      throw new Error('Путь манифеста Resona уже занят')
    }
    return { commit: ref.object.sha, tree: commit.tree.sha, manifest: manifest?.sha }
  }

  async readBlob(sha: string): Promise<Buffer> {
    if (!isSha(sha)) throw new Error('Некорректная ссылка на объект GitHub')
    const blob = await this.request<{ encoding: string; content: string; size: number }>(
      `/git/blobs/${sha}`,
    )
    if (blob.encoding !== 'base64' || blob.size > gitFileLimit)
      throw new Error('Некорректный объект GitHub')
    const bytes = Buffer.from(blob.content, 'base64')
    if (bytes.length !== blob.size) throw new Error('GitHub вернул неполный объект')
    verifyBlob(sha, bytes)
    return bytes
  }

  async writeBlob(bytes: Buffer): Promise<string> {
    if (bytes.length > gitFileLimit)
      throw new Error('Файл синхронизации превышает лимит GitHub в 100 MiB')
    const result = await this.request<{ sha: string }>('/git/blobs', 'POST', {
      encoding: 'base64',
      content: bytes.toString('base64'),
    })
    verifyBlob(result.sha, bytes)
    return result.sha
  }

  async publish(head: Head, manifest: string, objects: string[]): Promise<boolean> {
    const tree = await this.request<{ sha: string }>('/git/trees', 'POST', {
      base_tree: head.tree,
      tree: [
        { path: manifestPath, mode: '100644', type: 'blob', sha: manifest },
        ...objects.map((sha) => ({
          path: `.resona-sync-objects/${sha}`,
          mode: '100644',
          type: 'blob',
          sha,
        })),
      ],
    })
    if (!isSha(tree.sha)) throw new Error('Некорректный ответ GitHub')
    const commit = await this.request<{ sha: string }>('/git/commits', 'POST', {
      message: 'Synchronize Resona library',
      tree: tree.sha,
      parents: [head.commit],
    })
    if (!isSha(commit.sha)) throw new Error('Некорректный ответ GitHub')
    try {
      await this.request(`/git/refs/heads/${this.branchPath}`, 'PATCH', {
        sha: commit.sha,
        force: false,
      })
      return true
    } catch (error) {
      if (!(error instanceof GitHubError) || ![409, 422].includes(error.status)) throw error
      if ((await this.head(false))?.commit === head.commit) throw error
      return false
    }
  }
}
