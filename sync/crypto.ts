import { createCipheriv, createDecipheriv, randomBytes, scrypt } from 'node:crypto'

type Kind = 'manifest' | 'audio' | 'local-recovery'
const marker = Buffer.from('ResonaSync1\0')
const saltSize = 16
const nonceSize = 12
const tagSize = 16
const headerSize = marker.length + saltSize + nonceSize

export class Envelope {
  private readonly salt?: Buffer
  private readonly key?: Buffer

  private constructor(salt?: Buffer, key?: Buffer) {
    this.salt = salt
    this.key = key
  }

  static isEncrypted(bytes: Buffer): boolean {
    return bytes.subarray(0, marker.length).equals(marker)
  }

  static async open(encrypted: boolean, passphrase: string, existing?: Buffer): Promise<Envelope> {
    const sealed = existing && Envelope.isEncrypted(existing)
    if (existing && sealed !== encrypted) {
      throw new Error('Режим шифрования отличается от режима репозитория')
    }
    if (!encrypted) return new Envelope()
    if (!passphrase.trim()) throw new Error('Введите пароль Resona')
    if (existing && existing.length < headerSize + tagSize) throw new Error('Повреждён манифест Resona')
    const salt = existing?.subarray(marker.length, marker.length + saltSize) ?? randomBytes(saltSize)
    const key = await new Promise<Buffer>((resolve, reject) => {
      scrypt(
        passphrase,
        salt,
        32,
        { N: 2 ** 17, r: 8, p: 1, maxmem: 150 * 1024 * 1024 },
        (error, value) => {
          if (error) reject(error)
          else resolve(value)
        },
      )
    })
    return new Envelope(salt, key)
  }

  pack(bytes: Buffer, kind: Kind): Buffer {
    if (!this.key || !this.salt) return bytes
    const nonce = randomBytes(nonceSize)
    const header = Buffer.concat([marker, this.salt, nonce])
    const cipher = createCipheriv('aes-256-gcm', this.key, nonce)
    cipher.setAAD(Buffer.concat([header, Buffer.from(kind)]))
    return Buffer.concat([header, cipher.update(bytes), cipher.final(), cipher.getAuthTag()])
  }

  unpack(bytes: Buffer, kind: Kind): Buffer {
    if (!this.key || !this.salt) return bytes
    if (
      bytes.length < headerSize + tagSize ||
      !bytes.subarray(0, marker.length).equals(marker) ||
      !bytes.subarray(marker.length, marker.length + saltSize).equals(this.salt)
    ) {
      throw new Error('Повреждён зашифрованный файл Resona')
    }
    const header = bytes.subarray(0, headerSize)
    const decipher = createDecipheriv('aes-256-gcm', this.key, header.subarray(-nonceSize))
    decipher.setAAD(Buffer.concat([header, Buffer.from(kind)]))
    decipher.setAuthTag(bytes.subarray(-tagSize))
    try {
      return Buffer.concat([decipher.update(bytes.subarray(headerSize, -tagSize)), decipher.final()])
    } catch {
      throw new Error('Неверный пароль Resona или файл Resona повреждён')
    }
  }
}
