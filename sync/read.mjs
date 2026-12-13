import { execFile } from 'node:child_process'
import { createInterface } from 'node:readline'
import { stdin, stdout, stderr } from 'node:process'
import { Writable } from 'node:stream'
import { parseArgs, promisify } from 'node:util'
import { Envelope } from './crypto.ts'
import { readArchive } from './index.ts'
import { isSha, verifyBlob } from './github.ts'

const help = `Чтение локального клона Resona (Node.js 22.18+)

node sync/read.mjs --repo ПУТЬ [--ref ВЕТКА_ИЛИ_КОММИТ] [--id UUID] [--audio ИМЯ.flac] [--archived-objects]

Без --id выводится JSON-массив записей, с --id — одна запись.
С --audio и --id в stdout выводится FLAC.
С --archived-objects выводятся удалённые объекты; --id фильтрует их по исходной записи.
Фраза берётся из RESONA_PASSPHRASE или запрашивается в терминале без эха.`
const run = promisify(execFile)

async function secret() {
  if (process.env.RESONA_PASSPHRASE) return process.env.RESONA_PASSPHRASE
  if (!stdin.isTTY)
    throw new Error('Укажите фразу через RESONA_PASSPHRASE или запустите команду в терминале')
  const muted = new Writable({
    write(_chunk, _encoding, done) {
      done()
    },
  })
  const prompt = createInterface({ input: stdin, output: muted, terminal: true, historySize: 0 })
  stderr.write('Фраза шифрования: ')
  try {
    return await new Promise((resolve, reject) => {
      prompt.once('SIGINT', () => reject(new Error('Ввод фразы отменён')))
      prompt.once('close', () => reject(new Error('Ввод фразы завершён')))
      prompt.question('', resolve)
    })
  } finally {
    prompt.close()
    stderr.write('\n')
  }
}

async function main() {
  const { values } = parseArgs({
    options: {
      help: { type: 'boolean', short: 'h' },
      repo: { type: 'string' },
      ref: { type: 'string', default: 'HEAD' },
      id: { type: 'string' },
      audio: { type: 'string' },
      'archived-objects': { type: 'boolean' },
    },
  })
  if (values.help) {
    stdout.write(help + '\n')
    return
  }
  if (!values.repo) throw new Error('Укажите путь к локальному клону через --repo')
  if (values.audio && values['archived-objects']) throw new Error('Выберите аудио или архив объектов')
  if (values.audio && !values.id) throw new Error('Для --audio укажите --id записи')

  const env = {
    ...process.env,
    GIT_NO_LAZY_FETCH: '1',
    GIT_TERMINAL_PROMPT: '0',
    GIT_ALLOW_PROTOCOL: '',
  }
  delete env.RESONA_PASSPHRASE
  const git = async (args, message) => {
    try {
      return (
        await run('git', args, {
          cwd: values.repo,
          env,
          encoding: 'buffer',
          maxBuffer: 100 * 1024 * 1024,
        })
      ).stdout
    } catch {
      throw new Error(message)
    }
  }
  const ref = await git(
    ['rev-parse', '--verify', '--end-of-options', values.ref + '^{commit}'],
    'Не удалось найти коммит в локальном клоне',
  )
  const commit = ref.toString('utf8').trim()
  if (!isSha(commit)) throw new Error('Git вернул некорректный идентификатор коммита')
  const manifest = await git(
    ['rev-parse', '--verify', commit + ':.resona-sync-v1'],
    'В локальном коммите отсутствует манифест Resona',
  )
  const manifestSha = manifest.toString('utf8').trim()
  if (!isSha(manifestSha)) throw new Error('Git вернул некорректный идентификатор манифеста')
  const bytes = await git(
    ['cat-file', 'blob', manifestSha],
    'В локальном клоне отсутствует манифест Resona',
  )
  verifyBlob(manifestSha, bytes)
  const archive = await readArchive(bytes, Envelope.isEncrypted(bytes) ? await secret() : '')
  if (values['archived-objects']) {
    const objects = values.id
      ? archive.archivedObjects.filter((entry) => entry.entryId === values.id)
      : archive.archivedObjects
    stdout.write(JSON.stringify(objects, null, 2) + '\n')
    return
  }
  if (values.audio) {
    const audio = await archive.readAudio(values.id, values.audio, async (sha) => {
      const bytes = await git(
        ['cat-file', 'blob', commit + ':.resona-sync-objects/' + sha],
        'В локальном клоне отсутствует объект аудио',
      )
      verifyBlob(sha, bytes)
      return bytes
    })
    stdout.write(audio)
    return
  }
  const result = values.id ? archive.items.find((item) => item.id === values.id) : archive.items
  if (!result) throw new Error('Запись отсутствует в архиве')
  stdout.write(JSON.stringify(result, null, 2) + '\n')
}

main().catch((error) => {
  stderr.write(error.message + '\n')
  process.exitCode = 1
})
