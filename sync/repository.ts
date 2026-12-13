// Accept a repository URL from the address bar, never forward its query or credentials.
export function repositoryName(value: string) {
  const raw = value.trim()
  const match = raw.match(
    /^(?:(?:https?:\/\/)?(?:www\.)?github\.com\/|git@github\.com:)?([a-z0-9][a-z0-9-]{0,38}\/[a-z0-9_.-]{1,104})\/?(?:[?#].*)?$/i,
  )
  return match ? match[1].replace(/\.git$/i, '') : raw
}
export function validRepository(name: string) {
  return /^[a-z0-9][a-z0-9-]{0,38}\/[a-z0-9_.-]{1,100}$/i.test(name) && !/\/(\.|\.\.)$/.test(name)
}
