import { readFileSync } from 'node:fs'
import { connect } from 'node:net'
import { homedir } from 'node:os'
import { join } from 'node:path'

const [op, value, count] = process.argv.slice(2)
const { productName } = JSON.parse(readFileSync(join(__dirname, '../package.json'), 'utf8'))
const profile =
  process.env.RESONA_PROFILE ||
  join(process.env.APPDATA || join(homedir(), 'Library', 'Application Support'), productName)
function fail() {
  console.error('Open Resona and enable local CLI access under Settings → Analysis.')
  process.exitCode = 1
}
if (!['search', 'get'].includes(op) || !value || (count && !/^\d+$/.test(count))) {
  console.error('node cli.cjs search "query" [limit]\nnode cli.cjs get ID [offset]')
  process.exitCode = 2
} else
  try {
    const { path, token } = JSON.parse(readFileSync(join(profile, 'agent.json'), 'utf8'))
    const client = connect(path, () =>
      client.write(
        JSON.stringify({
          op,
          value,
          auth: token,
          [op === 'get' ? 'offset' : 'limit']: count ? Number(count) : undefined,
        }) + '\n',
      ),
    )
    client.setTimeout(10000, () => client.destroy(Error('timeout')))
    client.on('error', fail)
    let data = ''
    client.setEncoding('utf8')
    client.on('data', (chunk) => {
      data += chunk
    })
    client.on('end', () => {
      try {
        if (JSON.parse(data).error) process.exitCode = 1
        process.stdout.write(data)
      } catch {
        fail()
      }
    })
  } catch {
    fail()
  }
