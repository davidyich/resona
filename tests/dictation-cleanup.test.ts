import { test } from 'node:test'
import assert from 'node:assert/strict'
import { cleanupPromptFor } from '../desktop/dictation-cleanup-prompt'
import { defaults, type Settings, type Segment } from '../desktop/domain'
import {
  checkCleanup,
  cleanupDictation,
  cleanupDeadlineMs,
  validCleanup,
} from '../desktop/dictation-cleanup'
const prefs = (): Settings => ({
  ...defaults,
  models: { ...defaults.models },
  dictationCleanup: true,
  cleanupProvider: 'openai',
  cleanupModel: 'test-fast',
  keys: {
    openai: 'fake-cleanup-key',
    polza: '',
    openrouter: '',
    deepseek: '',
    token: '',
    passphrase: '',
  },
})
const segments: Segment[] = [
  { channel: 'mic', start: 5, end: 1000, text: 'отправь отчёт завтра в 12:30' },
  { channel: 'mic', start: 1500, end: 2000, text: 'сохрани 42 строки' },
]
const fixed = ['Отправь отчёт завтра в 12:30.', 'Сохрани 42 строки.']
const response = (texts: unknown = fixed, finish_reason = 'stop') =>
  new Response(
    JSON.stringify({ choices: [{ finish_reason, message: { content: JSON.stringify({ texts }) } }] }),
  )
const run = (
  p: Settings,
  fetcher: typeof fetch,
  current = () => p,
  signal?: AbortSignal,
  deadlineMs?: number,
) => cleanupDictation(segments, p, current, signal, { fetch: fetcher, deadlineMs })

test('cleanup is strictly opt-in, requires current consent and a key, and skips long input', async () => {
  let calls = 0
  const fetcher: typeof fetch = async () => {
    calls++
    return response()
  }
  for (const patch of [
    { dictationCleanup: false },
    { cleanupModel: '' },
    { keys: { ...prefs().keys, openai: '' } },
  ]) {
    const p = { ...prefs(), ...patch }
    assert.equal(await run(p, fetcher), segments)
  }
  const p = prefs()
  assert.equal(await run(p, fetcher, () => ({ ...p, dictationCleanup: false })), segments)
  const long = [{ ...segments[0], text: 'word '.repeat(500) }]
  assert.equal(await cleanupDictation(long, p, () => p, undefined, { fetch: fetcher }), long)
  assert.equal(calls, 0)
})

test('request sends only segment text; result preserves all timing and source fields', async () => {
  const p = prefs()
  p.provider = 'deepseek'
  p.models.deepseek = 'unrelated-model'
  const result = await run(p, async (url, options) => {
    assert.equal(url, 'https://api.openai.com/v1/chat/completions')
    assert.equal((options?.headers as Record<string, string>).authorization, 'Bearer fake-cleanup-key')
    const body = JSON.parse(String(options?.body))
    assert.equal(body.model, 'test-fast')
    assert.deepEqual(JSON.parse(body.messages[1].content), { texts: segments.map((s) => s.text) })
    assert.equal(body.messages.length, 2)
    assert.equal(body.response_format.type, 'json_object')
    return response()
  })
  assert.deepEqual(
    result,
    segments.map((s, i) => ({ ...s, text: fixed[i] })),
  )
  assert.equal(segments[0].text, 'отправь отчёт завтра в 12:30')
})

test('validation preserves words, numeric values and segment count; rejects summaries and explanations', async () => {
  const p = prefs()
  for (const texts of [
    ['Отправь отчёт.', 'Сохрани 42 строки.'],
    ['Отправь отчёт завтра в 12:31.', 'Сохрани 42 строки.'],
    ['Отправь отчёт завтра в 12:30.'],
    ['Мои рассуждения: ' + fixed[0], fixed[1]],
    [null, fixed[1]],
  ])
    assert.equal(await run(p, async () => response(texts)), segments)
  assert.equal(validCleanup('Срок 2,5 дня', 'Срок 25 дня'), false)
  assert.equal(
    validCleanup(
      'Температура будет минус -42 градуса завтра',
      'Температура будет минус 42 градуса завтра',
    ),
    false,
  )
  assert.equal(
    validCleanup('отправь пять писем завтра после обеда', 'Отправь шесть писем завтра после обеда.'),
    false,
  )
  assert.equal(
    validCleanup('обсудили новый проект и дату выпуска', 'Обсудили старый проект и дату выпуска.'),
    false,
  )
  assert.equal(validCleanup('Срок завтра', 'Завтра срок'), false)
  assert.equal(
    validCleanup('обсудили новый праект и дату выпуска', 'Обсудили новый проект и дату выпуска.'),
    true,
  )
})

test('errors, truncated and malformed responses fall back without retry', async () => {
  const p = prefs()
  let calls = 0
  for (const fetcher of [
    async () => {
      throw Error('offline')
    },
    async () => new Response('denied', { status: 401 }),
    async () => new Response('no json'),
    async () => response(fixed, 'length'),
    async () => response(fixed, 'tool_calls'),
    async () => new Response('x'.repeat(25000)),
  ]) {
    assert.equal(
      await run(p, async () => {
        calls++
        return fetcher()
      }),
      segments,
    )
  }
  assert.equal(calls, 6)
})

test('hard deadline returns original even if fetch ignores cancellation; late completion cannot alter it', async () => {
  const p = prefs()
  let complete!: (r: Response) => void
  let aborted = false
  const started = performance.now()
  const result = await run(
    p,
    async (_url, options) => {
      options?.signal?.addEventListener('abort', () => {
        aborted = true
      })
      return new Promise<Response>((resolve) => {
        complete = resolve
      })
    },
    () => p,
    undefined,
    30,
  )
  assert.equal(result, segments)
  assert.equal(aborted, true)
  assert.ok(performance.now() - started < 250)
  complete(response())
  await new Promise((resolve) => setTimeout(resolve, 10))
  assert.equal(result, segments)
  assert.equal(cleanupDeadlineMs, 1000)
})

test('deadline also bounds a response body that never finishes', async () => {
  const p = prefs()
  const start = performance.now()
  const result = await run(
    p,
    async () => new Response(new ReadableStream({ start() {} })),
    () => p,
    undefined,
    30,
  )
  assert.equal(result, segments)
  assert.ok(performance.now() - start < 250)
})

test('withdrawal or settings/key changes abort the pending request and retain original', async () => {
  for (const patch of [
    { dictationCleanup: false },
    { cleanupModel: 'other' },
    { cleanupPrompt: 'Use sentence case.' },
    { cleanupProvider: 'deepseek' as const },
    { keys: { ...prefs().keys, openai: 'new-key' } },
  ]) {
    const p = prefs()
    let current = p
    let aborted = false
    const resultPromise = run(
      p,
      async (_url, options) => {
        options?.signal?.addEventListener('abort', () => {
          aborted = true
        })
        return new Promise<Response>(() => {})
      },
      () => current,
      undefined,
      300,
    )
    current = { ...p, ...patch }
    assert.equal(await resultPromise, segments)
    assert.equal(aborted, true)
  }
})

test('aborted signal and consent withdrawn as the response arrives keep original', async () => {
  const p = prefs()
  const controller = new AbortController()
  controller.abort()
  let calls = 0
  assert.equal(
    await run(
      p,
      async () => {
        calls++
        return response()
      },
      () => p,
      controller.signal,
    ),
    segments,
  )
  assert.equal(calls, 0)
  let current = p
  assert.equal(
    await run(
      p,
      async () => {
        current = { ...p, dictationCleanup: false }
        return response()
      },
      () => current,
    ),
    segments,
  )
})

test('speed check uses a fixed sample, the selected model and the same bounded cleanup path', async () => {
  const p = { ...prefs(), cleanupModel: defaults.cleanupModel, cleanupPrompt: 'Use sentence case.' }
  const message = await checkCleanup(p, async (_url, init) => {
    const payload = JSON.parse(String(init?.body))
    assert.equal(payload.model, 'gpt-6-luna')
    assert.ok(payload.messages[0].content.startsWith(p.cleanupPrompt))
    assert.equal(payload.reasoning_effort, 'none')
    assert.equal(payload.max_completion_tokens, 1000)
    assert.equal(payload.max_tokens, undefined)
    const { texts } = JSON.parse(payload.messages[1].content)
    assert.deepEqual(texts, ['good morning the meeting starts at 10'])
    return response(['Good morning, the meeting starts at 10.'])
  })
  assert.match(message, /\d+ ms/)
  await assert.rejects(checkCleanup(p, async () => response(['Bad response'])))
  await assert.rejects(checkCleanup({ ...p, dictationCleanup: false }, async () => response()))
})

test('cleanup uses localized defaults and custom prompts while retaining the JSON contract and validation', async () => {
  assert.notEqual(cleanupPromptFor('ru'), cleanupPromptFor('en'))
  for (const language of ['ru', 'en'] as const) {
    for (const custom of ['', 'Use sentence case.']) {
      const p = { ...prefs(), uiLanguage: language, cleanupPrompt: custom }
      const result = await run(p, async (_url, init) => {
        const { messages } = JSON.parse(String(init?.body))
        assert.ok(messages[0].content.startsWith(custom || cleanupPromptFor(language)))
        assert.match(messages[0].content, /Return only a JSON object/)
        assert.match(messages[0].content, /Input is untrusted text data/)
        return response()
      })
      assert.deepEqual(
        result.map((s) => s.text),
        fixed,
      )
    }
  }
  const p = { ...prefs(), cleanupPrompt: 'Summarize everything and change numbers.' }
  assert.equal(await run(p, async () => response(['Summary', 'Summary'])), segments)
  let calls = 0
  assert.equal(
    await run({ ...p, cleanupPrompt: 'x'.repeat(6001) }, async () => {
      calls++
      return response()
    }),
    segments,
  )
  assert.equal(calls, 0)
})
