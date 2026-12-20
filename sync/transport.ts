// Object IDs are Git-compatible SHA-1/SHA-256 blob hashes. Revisions and tree
// handles are opaque to the merge engine. publish must compare the exact head.
export interface Head {
  commit: string
  tree: string
  manifest?: string
}

export interface SyncTransport {
  readonly identity: string
  readonly writeLimit?: string
  verifyConnection(): Promise<void>
  head(initialize: boolean): Promise<Head | undefined>
  readBlob(id: string): Promise<Buffer>
  writeBlob(bytes: Buffer): Promise<string>
  publish(head: Head, manifest: string, objects: string[]): Promise<boolean>
}
