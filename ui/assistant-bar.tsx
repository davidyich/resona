import { Spinner } from './spinner'
import {
  Fragment,
  useState,
  useRef,
  useEffect,
  useLayoutEffect,
  useMemo,
  useImperativeHandle,
  type Ref,
} from 'react'
import { ArrowUp, Search, Sparkles, X, Trash2, Plus, Shapes, FileText, BookOpen } from 'lucide-react'
import {
  maxAssistantReferences,
  type AssistantReference,
  type NoteEdit,
  type Snapshot,
  type Entry,
} from '../desktop/domain'
import type { SearchHit } from '../desktop/retrieval'
import type { AssistantReply } from '../desktop/assistant'
import { t } from '../desktop/i18n'
import { call, IconButton, icons, time, toast } from './common'
import { observeSearchBlur } from './floating-surfaces'
import { observeDockBlur } from './dock-blur'
import { SummaryIcon, summaryLabel } from './entry-label'
import { TopicEditor } from './detail'
import { NoteMarkdown } from './note-markdown'
import { AssistantDocumentReview } from './assistant-document-review'
import { AssistantRecipes } from './assistant-recipes'
import './assistant-bar.css'
import {
  assistantAvailable,
  mentionOptions,
  matchMentions,
  mentionKey,
  type Mention,
} from './assistant-mentions'

export type AssistantHandle = { editNote: (target: NoteEdit) => void }
type Turn = AssistantReply & {
  question: string
  noteEdit?: NoteEdit
  applied?: boolean
  createdFile?: Entry
}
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
  searchAll,
  handle,
  applyNoteEdit,
  openCreatedFile,
}: {
  handle: Ref<AssistantHandle>
  applyNoteEdit: (request: NoteEdit, result: string) => boolean
  openCreatedFile: (entry: Entry) => void
  s: Snapshot
  visible: boolean
  focusRequest: number
  follow: (hit: SearchHit) => void
  searchAll: (query: string) => void
}) {
  const [chat, setChat] = useState(() => localStorage.getItem(modeKey) === 'assistant')
  const [expanded, expand] = useState(false)
  const [hintDismissed, dismissHint] = useState(() => localStorage.getItem(hintKey) === 'true')
  const [query, search] = useState('')
  const [draft, write] = useState('')
  const [references, setReferences] = useState<AssistantReference[]>([])
  const [noteEdit, setNoteEdit] = useState<NoteEdit>()
  const previousDraft = useRef<{ text: string; sources: AssistantReference[] } | undefined>(undefined)
  const [caret, setCaret] = useState(0)
  const [mentionIndex, setMentionIndex] = useState(0)
  const [mentionHidden, hideMention] = useState(false)
  const menu = useRef<HTMLDivElement>(null)
  const [busy, wait] = useState(false)
  const [matches, show] = useState<{ query: string; hits: SearchHit[] }>()
  const [history, remember] = useState<Turn[]>([])
  const [editing, edit] = useState<Turn>()
  const [documentReview, reviewDocument] = useState<Turn>()
  const [recipesOpen, showRecipes] = useState(false)
  const [createdRecipe, setCreatedRecipe] = useState<string>()
  const resultPanel = useRef<HTMLDivElement>(null)
  const input = useRef<HTMLTextAreaElement>(null)
  const bar = useRef<HTMLDivElement>(null)
  const log = useRef<HTMLDivElement>(null)
  const generation = useRef(0)
  const chatDismissed = useRef(false)
  const p = s.prefs
  const enabled = assistantAvailable(s)
  const mode = chat && enabled
  const active = visible && expanded
  const needle = query.trim().replace(/\s+/g, ' ')
  const hits = matches?.query === needle ? matches.hits : undefined
  const emptyChat = !history.length && !busy
  const mention =
    mode && active && !busy && !mentionHidden ? /(?:^|\s)@([^@\n]*)$/.exec(draft.slice(0, caret)) : null
  const mentionOpen = !!mention && references.length < maxAssistantReferences
  const needsOptions = mode && (mentionOpen || references.length > 0)
  const options = useMemo(
    () => (needsOptions ? mentionOptions(s) : []),
    [needsOptions, s.entries, p.uiLanguage, p.showObjects, p.showTasks, p.showDictations],
  )
  const picked = references.flatMap(
    (ref) => options.find((row) => mentionKey(row) === mentionKey(ref)) ?? [],
  )
  const choices = mentionOpen ? matchMentions(options, references, mention![1]) : []
  const currentChoice = Math.min(mentionIndex, choices.length - 1)
  const popup = active && !mentionOpen && (mode ? !emptyChat || !hintDismissed : !!needle)
  useImperativeHandle(handle, () => ({
    editNote(target) {
      if (!enabled || !visible) return
      if (busy) {
        toast(t('Дождитесь ответа ассистента.', 'Wait for the assistant to finish.'))
        return
      }
      if (!noteEdit) previousDraft.current = { text: draft, sources: references }
      const prompt = t('Отредактируй заметки. ', 'Edit the notes. ')
      setNoteEdit(target)
      if (target.entryId !== noteEdit?.entryId) {
        write(prompt)
        setReferences([{ entryId: target.entryId }])
        setCaret(prompt.length)
      }
      setChat(true)
      saveMode(true)
      hideMention(true)
      chatDismissed.current = false
      expand(true)
      requestAnimationFrame(() => {
        const field = input.current
        field?.focus({ preventScroll: true })
        field?.setSelectionRange(field.value.length, field.value.length)
      })
    },
  }))
  function resetComposer() {
    const previous = previousDraft.current
    previousDraft.current = undefined
    setNoteEdit(undefined)
    write(previous?.text ?? '')
    setReferences(previous?.sources ?? [])
    setCaret(previous?.text.length ?? 0)
    hideMention(true)
  }
  function removeReference(row: AssistantReference) {
    if (noteEdit && !row.topicId && noteEdit.entryId === row.entryId) {
      resetComposer()
      return
    }
    setReferences((rows) => rows.filter((r) => mentionKey(r) !== mentionKey(row)))
  }
  function chooseMention(row: Mention) {
    if (!mention || busy) return
    setReferences((rows) => [...rows, { entryId: row.entryId, topicId: row.topicId }])
    const start = caret - mention[1].length - 1
    write(draft.slice(0, start) + draft.slice(caret))
    setCaret(start)
    hideMention(true)
    requestAnimationFrame(() => {
      input.current?.focus({ preventScroll: true })
      input.current?.setSelectionRange(start, start)
    })
  }
  useLayoutEffect(() => {
    if (mentionOpen) {
      const viewport = menu.current?.querySelector<HTMLElement>('.assistant-mentions-scroll')
      if (viewport && currentChoice === 0) viewport.scrollTop = 0
      else viewport?.querySelector('[aria-selected=true]')?.scrollIntoView({ block: 'nearest' })
    }
  }, [currentChoice, mentionOpen, caret])
  useLayoutEffect(() => {
    if (!visible || !s.prefs.glass || !bar.current) return
    return observeSearchBlur(
      bar.current,
      mentionOpen ? menu.current : popup ? resultPanel.current : null,
    )
  }, [visible, s.prefs.glass, mentionOpen, popup])
  const handledFocus = useRef(focusRequest)
  useLayoutEffect(() => {
    if (visible && bar.current) return observeDockBlur(bar.current)
  }, [visible])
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
    observer.observe(node.parentElement ?? node, { box: 'border-box' })
    return () => {
      observer.disconnect()
      main.style.removeProperty('--library-half-height')
    }
  }, [visible])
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
    const entry = createdRecipe && s.entries.find((item) => item.id === createdRecipe)
    if (!entry) return
    expand(false)
    setCreatedRecipe(undefined)
    follow({ id: entry.id, title: entry.title, kind: entry.kind, snippet: '', field: 'notes' })
  }, [createdRecipe, s.entries, follow])
  useEffect(() => {
    generation.current++
    remember([])
    if (previousDraft.current) write(previousDraft.current.text)
    previousDraft.current = undefined
    setNoteEdit(undefined)
    setReferences([])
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
    if (picked.length !== references.length) {
      if (noteEdit && !picked.some((r) => r.entryId === noteEdit.entryId && !r.topicId)) resetComposer()
      else setReferences(picked.map(({ entryId, topicId }) => ({ entryId, topicId })))
      toast(
        t(
          'Один из источников больше недоступен. Проверьте выбор.',
          'A source is no longer available. Review your selection.',
        ),
      )
      return
    }
    const id = generation.current
    wait(true)
    const result = await call<AssistantReply>({
      op: 'ask',
      question,
      references,
      noteEdit,
      history: noteEdit
        ? []
        : history
            .filter((turn) => !turn.noteEdit)
            .slice(-3)
            .flatMap((turn) => [
              { role: 'user' as const, content: turn.question },
              { role: 'assistant' as const, content: turn.answer },
            ]),
    })
    if (id !== generation.current) return
    wait(false)
    if (result) {
      remember((h) => [...h.slice(-11), { question, ...result, noteEdit }])
      resetComposer()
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
  function visitCreatedFile(entry: Entry) {
    collapse()
    openCreatedFile(entry)
  }
  function source(hit: SearchHit, i: number, short = false) {
    const entry =
      !hit.objectId && hit.kind === 'note' ? s.entries.find((entry) => entry.id === hit.id) : undefined
    const summary = entry?.dayKey ? summaryLabel(entry) : undefined
    const I = summary ? SummaryIcon : icons[hit.kind]
    return (
      <button key={i} className="library-hit" type="button" onClick={() => visit(hit)}>
        {short ? <b>[{i + 1}]</b> : hit.objectId ? <Shapes size={16} /> : <I size={16} />}
        <span>
          <strong>{hit.objectId ? hit.objectTitle || hit.snippet : hit.title}</strong>
          {!short && hit.title !== hit.snippet && (
            <small>{summary || (hit.objectId ? hit.title : hit.snippet)}</small>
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
      className="library-bar"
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
      {mode && active && picked.length > 0 && (
        <div className="assistant-reference-tokens">
          {picked.map((row) => (
            <button
              type="button"
              key={mentionKey(row)}
              disabled={busy}
              data-hint={row.title}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => {
                input.current?.focus()
                removeReference(row)
              }}
              aria-label={t('Убрать источник ', 'Remove source ') + row.title}
            >
              <span>@{row.title}</span>
              <X size={13} aria-hidden />
            </button>
          ))}
        </div>
      )}
      {mentionOpen && (
        <div
          className="assistant-mentions"
          ref={menu}
          role="listbox"
          id="assistant-mentions"
          aria-label={t('Источники', 'Sources')}
        >
          <div className="assistant-mentions-scroll">
            {choices.length ? (
              choices.map((row, i) => {
                const Icon =
                  row.kind === 'object' ? Shapes : row.kind === 'file' ? FileText : icons[row.kind]
                return (
                  <Fragment key={mentionKey(row)}>
                    {(i === 0 || choices[i - 1].dayKey !== row.dayKey) && (
                      <div className="assistant-mention-date" role="presentation">
                        {row.date}
                      </div>
                    )}
                    <button
                      type="button"
                      data-hint={row.title}
                      role="option"
                      tabIndex={-1}
                      id={'assistant-mention-' + i}
                      aria-selected={i === currentChoice}
                      aria-label={row.title + ' · ' + row.detail + ' · ' + row.date}
                      onPointerMove={() => setMentionIndex(i)}
                      onPointerDown={(e) => e.preventDefault()}
                      onClick={() => chooseMention(row)}
                    >
                      <Icon size={17} aria-hidden />
                      <span>
                        <strong>{row.title}</strong>
                        <small>{row.detail}</small>
                      </span>
                    </button>
                  </Fragment>
                )
              })
            ) : (
              <p>{t('Совпадений нет', 'No matches')}</p>
            )}
          </div>
        </div>
      )}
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
          } else if (query.trim()) {
            collapse()
            searchAll(query)
          }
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
          onSelect={(event) => setCaret(event.currentTarget.selectionStart)}
          aria-autocomplete={mode ? 'list' : undefined}
          aria-controls={mode && mentionOpen ? 'assistant-mentions' : undefined}
          aria-activedescendant={
            mode && mentionOpen && choices.length ? 'assistant-mention-' + currentChoice : undefined
          }
          onKeyDown={(event) => {
            if (
              mode &&
              !busy &&
              !draft &&
              references.length &&
              event.key === 'Backspace' &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault()
              removeReference(references[references.length - 1])
              return
            }
            if (mode && mentionOpen && !event.nativeEvent.isComposing && !event.shiftKey) {
              if (event.key === 'Escape') {
                event.preventDefault()
                event.stopPropagation()
                hideMention(true)
                return
              }
              if (!choices.length && event.key === 'Enter') {
                event.preventDefault()
                return
              }
              if (choices.length && ['ArrowDown', 'ArrowUp', 'Tab', 'Enter'].includes(event.key)) {
                event.preventDefault()
                event.stopPropagation()
                if (event.key === 'ArrowDown' || event.key === 'ArrowUp')
                  setMentionIndex(
                    () =>
                      (currentChoice + (event.key === 'ArrowDown' ? 1 : choices.length - 1)) %
                      choices.length,
                  )
                else chooseMention(choices[Math.min(mentionIndex, choices.length - 1)])
                return
              }
            }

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
              ? t('Спросить… @ для выбора', 'Ask… @ for sources')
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
            if (mode) {
              write(e.target.value)
              setCaret(e.target.selectionStart)
              hideMention(false)
              setMentionIndex(0)
            } else {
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
              <IconButton
                label={t('Рецепты ассистента', 'Assistant recipes')}
                disabled={busy}
                onClick={() => showRecipes(true)}
              >
                <BookOpen size={15} />
              </IconButton>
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
              {emptyChat && !hintDismissed && noteEdit && (
                <p>
                  {t(
                    'Опишите, что изменить или добавить. Ассистент получит черновик и расшифровку. Вы сможете проверить результат перед применением.',
                    'Describe what to change or add. The assistant will receive the draft and transcript. Review the result before applying it.',
                  )}
                </p>
              )}
              {emptyChat && !hintDismissed && !noteEdit && (
                <p>
                  {t(
                    'Введите @, чтобы выбрать встречу, объект или файл. Модель получит вопрос, недавние сообщения и фрагменты выбранных источников. Без выбора Resona найдёт их сама.',
                    'Type @ to choose a meeting, object or file. The model receives your question, recent messages and excerpts from those sources. Otherwise Resona finds relevant excerpts for you.',
                  )}
                </p>
              )}
              {history.map((turn, i) => (
                <div className="assistant-turn" key={i}>
                  <div className="assistant-question">{turn.question}</div>
                  <NoteMarkdown
                    value={turn.answer}
                    entries={s.entries}
                    openEntry={(id) => {
                      const entry = s.entries.find((item) => item.id === id)
                      if (entry)
                        visit({ id, title: entry.title, kind: entry.kind, snippet: entry.title })
                    }}
                    openObject={(id, objectId) => {
                      const entry = s.entries.find((item) => item.id === id)
                      if (entry)
                        visit({ id, objectId, title: entry.title, kind: entry.kind, snippet: '' })
                    }}
                  />
                  {turn.coverage &&
                    (turn.coverage.truncated || turn.coverage.unreadableSources > 0) && (
                      <p className="assistant-context-note">
                        {t('Использованы фрагменты источников.', 'Source excerpts were used.')}{' '}
                        {turn.coverage.omittedSources > 0 &&
                          t(
                            `Не вошло источников: ${turn.coverage.omittedSources}.`,
                            `Sources outside the limit: ${turn.coverage.omittedSources}.`,
                          )}{' '}
                        {turn.coverage.unreadableSources > 0 &&
                          t(
                            `Недоступно или без читаемого текста: ${turn.coverage.unreadableSources}.`,
                            `Unavailable or without readable text: ${turn.coverage.unreadableSources}.`,
                          )}
                      </p>
                    )}
                  {turn.sources.map((hit, n) =>
                    !/\[\d+\]/.test(turn.answer) || turn.answer.includes('[' + (n + 1) + ']')
                      ? source(hit, n, true)
                      : null,
                  )}
                  {turn.noteEdit && (
                    <button
                      className="secondary proposal"
                      disabled={turn.applied}
                      onClick={() => {
                        if (!applyNoteEdit(turn.noteEdit!, turn.answer)) {
                          toast(
                            t(
                              'Откройте исходную запись. Если текст изменился, запросите правку заново.',
                              'Open the original recording. If the text changed, request a new edit.',
                            ),
                          )
                          return
                        }
                        remember((h) =>
                          h.map((item) => (item === turn ? { ...item, applied: true } : item)),
                        )
                        collapse()
                      }}
                    >
                      {turn.applied
                        ? t('Применено к черновику', 'Applied to draft')
                        : t('Применить к черновику', 'Apply to draft')}
                    </button>
                  )}
                  {turn.proposal && (
                    <button className="secondary proposal" onClick={() => edit(turn)}>
                      <Plus size={15} />
                      <span>
                        {t('Проверить и добавить', 'Review and add')} · {turn.proposal.title}
                      </span>
                    </button>
                  )}
                  {turn.document && (
                    <button className="secondary proposal" onClick={() => reviewDocument(turn)}>
                      <FileText size={15} />
                      <span>
                        {t('Проверить и создать файл', 'Review and create file')} · {turn.document.name}
                      </span>
                    </button>
                  )}
                  {turn.createdFile && (
                    <button
                      className="secondary proposal"
                      onClick={() => visitCreatedFile(turn.createdFile!)}
                    >
                      <FileText size={15} />
                      <span>
                        {t('Открыть файл', 'Open file')} · {turn.createdFile.objects[0].file?.name}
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
              <>
                {hits.map((hit, i) => source(hit, i))}
                <button
                  className="library-all-results"
                  onClick={() => {
                    collapse()
                    searchAll(query)
                  }}
                >
                  {t('Все результаты', 'All results')} <kbd>Enter</kbd>
                </button>
              </>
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
          save={async (object, description) => {
            const newTypes =
              object.customType && description ? [{ name: object.customType, description }] : undefined
            const saved = await call<Entry>({
              op: 'createObject',
              object,
              fromAssistant: true,
              newTypes,
            })
            if (!saved) return false
            remember((h) =>
              h.map((turn) => (turn === editing ? { ...turn, proposal: undefined } : turn)),
            )
            toast(t('Добавлено в библиотеку', 'Added to library'))
            return true
          }}
        />
      )}
      {documentReview?.document && (
        <AssistantDocumentReview
          document={documentReview.document}
          close={() => reviewDocument(undefined)}
          saved={(entry) => {
            remember((h) =>
              h.map((turn) =>
                turn === documentReview ? { ...turn, document: undefined, createdFile: entry } : turn,
              ),
            )
            toast(t('Файл создан в библиотеке', 'File created in library'))
            visitCreatedFile(entry)
          }}
        />
      )}
      {recipesOpen && (
        <AssistantRecipes
          recipes={p.recipes}
          close={() => showRecipes(false)}
          created={(id) => setCreatedRecipe(id)}
        />
      )}
    </div>
  )
}
