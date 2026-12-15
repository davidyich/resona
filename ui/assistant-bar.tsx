import { Spinner } from './spinner'
import { useState, useRef, useEffect, useLayoutEffect } from 'react'
import { ArrowUp, Search, Sparkles, X, Trash2, Plus, Shapes } from 'lucide-react'
import type { Snapshot, Entry } from '../desktop/domain'
import type { SearchHit } from '../desktop/retrieval'
import type { AssistantReply } from '../desktop/assistant'
import { t } from '../desktop/i18n'
import { call, IconButton, icons, time, toast } from './common'
import { TopicEditor } from './detail'
import './assistant-bar.css'

type Turn = AssistantReply & { question: string }
const modeKey = 'libraryMode'
const hintKey = 'resona.assistantHintDismissed'

function saveMode(chat: boolean) {
  localStorage.setItem(modeKey, chat ? 'assistant' : 'search')
}
export function AssistantBar({
  s,
  visible,
  focusRequest,
  follow,
  inline = false,
}: {
  s: Snapshot
  visible: boolean
  inline?: boolean
  focusRequest: number
  follow: (hit: SearchHit) => void
}) {
  const [chat, setChat] = useState(() => localStorage.getItem(modeKey) === 'assistant')
  const [expanded, expand] = useState(false)
  const [hintDismissed, dismissHint] = useState(() => localStorage.getItem(hintKey) === 'true')
  const [query, search] = useState('')
  const [draft, write] = useState('')
  const [busy, wait] = useState(false)
  const [matches, show] = useState<{ query: string; hits: SearchHit[] }>()
  const [history, remember] = useState<Turn[]>([])
  const [editing, edit] = useState<Turn>()
  const resultPanel = useRef<HTMLDivElement>(null)
  const input = useRef<HTMLTextAreaElement>(null)
  const bar = useRef<HTMLDivElement>(null)
  const log = useRef<HTMLDivElement>(null)
  const generation = useRef(0)
  const chatDismissed = useRef(false)
  const p = s.prefs
  const enabled = !!(p.assistantEnabled && s.keys[p.assistantProvider] && p.assistantModel.trim())
  const mode = chat && enabled
  const active = visible && expanded
  const needle = query.trim().replace(/\s+/g, ' ')
  const hits = matches?.query === needle ? matches.hits : undefined
  const emptyChat = !history.length && !busy
  const popup = active && (mode ? !emptyChat || !hintDismissed : !!needle)
  const handledFocus = useRef(focusRequest)
  useLayoutEffect(() => {
    const node = bar.current
    const main = node?.closest('main')
    if (!node || !main || !visible) return
    let height = 0
    const observer = new ResizeObserver(([entry]) => {
      const next = entry.borderBoxSize[0].blockSize
      if (next === height) return
      height = next
      if (height) main.style.setProperty('--library-half-height', height / 2 + 'px')
      else main.style.removeProperty('--library-half-height')
    })
    observer.observe(node, { box: 'border-box' })
    return () => {
      observer.disconnect()
      main.style.removeProperty('--library-half-height')
    }
  }, [visible, inline])
  useLayoutEffect(() => {
    if (!visible || handledFocus.current === focusRequest) return
    saveMode(false)
    setChat(false)
    if (mode) return
    handledFocus.current = focusRequest
    expand(true)
    input.current?.focus({ preventScroll: true })
    input.current?.select()
  }, [focusRequest, mode, visible])
  useEffect(() => {
    if (!visible) expand(false)
  }, [visible])
  useEffect(() => {
    generation.current++
    remember([])
    wait(false)
    edit(undefined)
  }, [
    enabled,
    p.assistantProvider,
    p.assistantModel,
    p.showObjects,
    p.showTasks,
    p.showDictations,
    p.objectMode,
  ])
  useEffect(() => {
    if (!active) return
    const outside = (e: PointerEvent) => {
      if (!bar.current?.contains(e.target as Node) && !(e.target as Element).closest('dialog')) {
        chatDismissed.current = true
        expand(false)
      }
    }
    document.addEventListener('pointerdown', outside)
    return () => document.removeEventListener('pointerdown', outside)
  }, [active])
  useEffect(() => {
    if (!active || mode || !needle) return
    let cancelled = false
    const id = setTimeout(async () => {
      const results = await call<SearchHit[]>({ op: 'search', query: needle })
      if (!cancelled) show({ query: needle, hits: results ?? [] })
    }, 120)
    return () => {
      clearTimeout(id)
      cancelled = true
    }
  }, [active, mode, needle, s.entries])
  useEffect(() => {
    if (active && mode && log.current) log.current.scrollTop = log.current.scrollHeight
  }, [history, busy, active, mode])

  async function send() {
    const question = draft.trim()
    if (!enabled || !question || busy) return
    const id = generation.current
    wait(true)
    const result = await call<AssistantReply>({
      op: 'ask',
      question,
      history: history.slice(-3).flatMap((turn) => [
        { role: 'user' as const, content: turn.question },
        { role: 'assistant' as const, content: turn.answer },
      ]),
    })
    if (id !== generation.current) return
    wait(false)
    if (result) {
      remember((h) => [...h.slice(-11), { question, ...result }])
      write('')
    }
  }
  function collapse() {
    if (mode && emptyChat && popup) {
      dismissHint(true)
      localStorage.setItem(hintKey, 'true')
    }
    chatDismissed.current = true
    if (document.activeElement instanceof HTMLElement && bar.current?.contains(document.activeElement))
      document.activeElement.blur()
    expand(false)
  }
  function visit(hit: SearchHit) {
    if (document.activeElement instanceof HTMLElement && bar.current?.contains(document.activeElement))
      document.activeElement.blur()
    expand(false)
    follow(hit)
  }
  function source(hit: SearchHit, i: number, short = false) {
    const I = icons[hit.kind]
    return (
      <button key={i} className="library-hit" type="button" onClick={() => visit(hit)}>
        {short ? <b>[{i + 1}]</b> : hit.objectId ? <Shapes size={16} /> : <I size={16} />}
        <span>
          <strong>{hit.objectId ? hit.snippet : hit.title}</strong>
          {!short && hit.title !== hit.snippet && (
            <small>{hit.objectId ? hit.title : hit.snippet}</small>
          )}
        </span>
        {hit.kind !== 'dictation' && !hit.objectId && hit.at != null && <time>{time(hit.at)}</time>}
      </button>
    )
  }
  if (!visible) return null
  return (
    <div
      ref={bar}
      className={'library-bar' + (inline ? ' library-bar-inline' : '')}
      data-expanded={active}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) {
          chatDismissed.current = true
          expand(false)
        }
      }}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing || (e.target as Element).closest('dialog')) return
        if (e.key === 'Escape' && active) {
          e.preventDefault()
          e.stopPropagation()
          collapse()
          return
        }
        if (mode || !popup || (e.key !== 'ArrowDown' && e.key !== 'ArrowUp')) return
        const field = input.current
        if (field && e.target === field) {
          if (
            e.shiftKey ||
            e.ctrlKey ||
            e.metaKey ||
            e.altKey ||
            field.selectionStart !== field.selectionEnd
          )
            return
          // Leave vertical cursor movement to the editor inside a wrapped query.
          if (
            field.clientHeight > 32 &&
            (e.key === 'ArrowUp' ? field.selectionStart > 0 : field.selectionEnd < field.value.length)
          )
            return
        }
        const options = Array.from(
          resultPanel.current?.querySelectorAll<HTMLButtonElement>('.library-hit') ?? [],
        )
        if (!options.length) return
        const index = options.indexOf(e.target as HTMLButtonElement)
        if (e.target !== input.current && index === -1) return
        e.preventDefault()
        if (index === 0 && e.key === 'ArrowUp') input.current?.focus()
        else if (index >= 0) options[index + (e.key === 'ArrowDown' ? 1 : -1)]?.focus()
        else options[e.key === 'ArrowDown' ? 0 : options.length - 1]?.focus()
      }}
    >
      <form
        className="library-input"
        role={mode ? undefined : 'search'}
        onClick={(e) => {
          if (e.detail && !(e.target as Element).closest('button, textarea'))
            input.current?.focus({ preventScroll: true })
        }}
        onSubmit={(e) => {
          e.preventDefault()
          expand(true)
          if (mode) {
            input.current?.focus({ preventScroll: true })
            void send()
          } else if (popup && hits?.[0]) visit(hits[0])
        }}
      >
        {enabled ? (
          <div className="library-modes" data-chat={mode} role="group" aria-label={t('Режим', 'Mode')}>
            {(['search', 'chat'] as const).map((value) => (
              <IconButton
                key={value}
                label={value === 'chat' ? t('Ассистент', 'Assistant') : t('Поиск', 'Search')}
                aria-pressed={mode === (value === 'chat')}
                onClick={() => {
                  setChat(value === 'chat')
                  saveMode(value === 'chat')
                  chatDismissed.current = false
                  input.current?.focus({ preventScroll: true })
                  expand(true)
                }}
              >
                {value === 'chat' ? <Sparkles size={16} /> : <Search size={16} />}
              </IconButton>
            ))}
          </div>
        ) : (
          <Search size={18} />
        )}
        <textarea
          ref={input}
          rows={1}
          enterKeyHint={mode ? 'send' : 'search'}
          onKeyDown={(event) => {
            if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return
            event.preventDefault()
            event.stopPropagation()
            event.currentTarget.form?.requestSubmit()
          }}
          maxLength={2000}
          aria-label={
            mode ? t('Вопрос ассистенту', 'Ask assistant') : t('Поиск по библиотеке', 'Search library')
          }
          placeholder={
            mode
              ? t('Спросить о записях…', 'Ask about recordings…')
              : enabled
                ? t('Найти в библиотеке…', 'Find in library…')
                : t('Поиск по библиотеке', 'Search library')
          }
          onFocus={() => {
            if (!mode || !chatDismissed.current) expand(true)
          }}
          onClick={() => {
            chatDismissed.current = false
            expand(true)
          }}
          readOnly={mode && busy}
          value={mode ? draft : query}
          onChange={(e) => {
            chatDismissed.current = false
            expand(true)
            if (mode) write(e.target.value)
            else {
              show(undefined)
              search(e.target.value)
            }
          }}
        />
        {mode ? (
          <IconButton
            className="send"
            type="submit"
            label={t('Отправить', 'Send')}
            disabled={busy || !draft.trim()}
          >
            {busy ? <Spinner /> : <ArrowUp />}
          </IconButton>
        ) : query ? (
          <IconButton
            type="button"
            label={t('Очистить', 'Clear')}
            onClick={() => {
              search('')
              input.current?.focus()
            }}
          >
            <X size={15} />
          </IconButton>
        ) : (
          <kbd>{s.mac ? '⌘' : 'Ctrl '}K</kbd>
        )}
      </form>
      <div ref={resultPanel} className="library-results" data-open={popup} inert={!popup}>
        {mode ? (
          <>
            <div className="assistant-heading">
              <Sparkles size={16} />
              <span>{p.assistantModel}</span>
              {history.length > 0 && (
                <IconButton
                  label={t('Очистить чат', 'Clear chat')}
                  disabled={busy}
                  onClick={() => remember([])}
                >
                  <Trash2 size={15} />
                </IconButton>
              )}
              <IconButton
                label={
                  emptyChat ? t('Скрыть подсказку', 'Dismiss hint') : t('Свернуть чат', 'Collapse chat')
                }
                onClick={collapse}
              >
                <X size={15} />
              </IconButton>
            </div>
            <div ref={log} className="library-matches" role="log">
              {emptyChat && !hintDismissed && (
                <p>
                  {t(
                    'Задайте вопрос о записях. Модели отправятся вопрос, недавние сообщения и до восьми найденных фрагментов.',
                    'Ask about your recordings. The model receives your question, recent messages and up to eight matching excerpts.',
                  )}
                </p>
              )}
              {history.map((turn, i) => (
                <div className="assistant-turn" key={i}>
                  <div className="assistant-question">{turn.question}</div>
                  <div>{turn.answer}</div>
                  {turn.sources.map((hit, n) =>
                    !/\[\d+\]/.test(turn.answer) || turn.answer.includes('[' + (n + 1) + ']')
                      ? source(hit, n, true)
                      : null,
                  )}
                  {turn.proposal && (
                    <button className="secondary proposal" onClick={() => edit(turn)}>
                      <Plus size={15} />
                      <span>
                        {t('Проверить и добавить', 'Review and add')} · {turn.proposal.title}
                      </span>
                    </button>
                  )}
                </div>
              ))}
              {busy && (
                <p>
                  <Spinner size={16} /> {t('Готовлю ответ…', 'Preparing answer…')}
                </p>
              )}
            </div>
          </>
        ) : (
          <div className="library-matches" aria-live="polite">
            {!hits ? (
              <p>{t('Ищем…', 'Searching…')}</p>
            ) : hits.length ? (
              hits.map((hit, i) => source(hit, i))
            ) : (
              <p>{t('Совпадений нет. Попробуйте другое слово.', 'No matches. Try another word.')}</p>
            )}
          </div>
        )}
      </div>
      {editing?.proposal && (
        <TopicEditor
          prefs={p}
          entries={s.entries}
          topic={editing.proposal}
          close={() => edit(undefined)}
          save={async (object) => {
            const saved = await call<Entry>({ op: 'createObject', object, fromAssistant: true })
            if (!saved) return false
            remember((h) =>
              h.map((turn) => (turn === editing ? { ...turn, proposal: undefined } : turn)),
            )
            toast(t('Добавлено в библиотеку', 'Added to library'))
            return true
          }}
        />
      )}
    </div>
  )
}
