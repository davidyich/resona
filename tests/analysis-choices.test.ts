import { test } from 'node:test'
import assert from 'node:assert/strict'
import { analyze } from '../desktop/analysis'
import { entry, defaults, type Settings } from '../desktop/domain'
import { repositoryName, validRepository } from '../sync/repository'

test('A summary can name an untitled meeting and raise supported tasks without generating fact objects', async (t) => {
  const item = entry('meeting', 'Meeting', '')
  item.titleSource = 'default'
  const quote = 'Please send the release plan urgently.'
  item.segments = [{ start: 0, end: 1600, channel: 'mic', text: quote }]
  const prefs: Settings = {
    ...defaults,
    showTasks: true,
    showObjects: true,
    keys: { openai: 'fixture', deepseek: '', polza: '', openrouter: '', token: '', passphrase: '' },
  }
  t.mock.method(globalThis, 'fetch', async () =>
    Response.json({
      choices: [
        {
          message: {
            content: JSON.stringify({
              title: ' Release   planning meeting ',
              summary: 'Send plan',
              objects: [
                { type: 'task', title: 'Send plan', line: 0, quote, priority: 'raised' },
                { type: 'fact', title: 'A plan exists', line: 0, quote },
                {
                  type: 'task',
                  title: 'Invented',
                  line: 0,
                  quote: 'Missing evidence',
                  priority: 'raised',
                },
              ],
            }),
          },
        },
      ],
    }),
  )
  const result = await analyze(prefs, item)
  assert.equal(result.title, 'Release planning meeting')
  assert.deepEqual(
    result.objects.map((o) => [o.title, o.priority]),
    [['Send plan', 'raised']],
  )
  item.titleSource = 'manual'
  assert.equal((await analyze(prefs, item)).title, undefined)
  delete item.titleSource
  assert.equal((await analyze(prefs, item)).title, undefined)
})

test('Sync accepts a GitHub repository URL but ignores neither other hosts nor invalid paths', () => {
  for (const name of [
    'user/lib',
    ' https://github.com/user/lib.git/ ',
    'https://github.com/user/lib?tab=readme',
    'git@github.com:user/lib.git',
  ])
    assert.equal(repositoryName(name), 'user/lib')
  for (const name of [
    'https://github.com.example.com/user/lib',
    'user/..',
    'user/lib/blob/file',
    'https://github.com/user/lib/issues/3',
  ])
    assert.equal(validRepository(repositoryName(name)), false)
})
