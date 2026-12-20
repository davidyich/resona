export type SyncProvider = 'github' | 'cloudflare'

export const validLibrary = (value: string) => /^[a-z0-9][a-z0-9_-]{0,63}$/.test(value)

// Accept an origin only: never send credentials to a URL containing userinfo,
// redirects, query parameters or an accidentally pasted dashboard path.
export function cloudflareEndpoint(value: string): string {
  const url = new URL(value.trim())
  if (
    url.protocol !== 'https:' ||
    url.username ||
    url.password ||
    url.pathname !== '/' ||
    url.search ||
    url.hash
  )
    throw new Error('Укажите HTTPS-адрес Worker без пути, параметров и пароля')
  return url.origin
}

export function validCloudflareEndpoint(value: string): boolean {
  try {
    cloudflareEndpoint(value)
    return true
  } catch {
    return false
  }
}
