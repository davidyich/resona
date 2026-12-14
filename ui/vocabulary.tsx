import { Spinner } from './spinner'
import { useRef, useState, type FormEvent } from 'react'
import { ChevronRight, Mic, Pencil, Plus, Trash2 } from 'lucide-react'
import type { Snapshot } from '../desktop/domain'
import { t } from '../desktop/i18n'
import {
  validateVocabulary,
  vocabularyLimits,
  vocabularyModel,
  type VocabularyEntry,
} from '../desktop/vocabulary'
import { call, IconButton, Modal } from './common'
import { Select } from './controls'
import './vocabulary.css'

const aliasKey = (text: string) => text.trim().replace(/\s+/gu, ' ').toLowerCase()

function parseAliases(text: string) {
  return Array.from(
    text.matchAll(
      /(?:^|[,\r\n\u2028\u2029])[^\S\r\n\u2028\u2029]*(?:"((?:[^"\r\n\u2028\u2029]|"")*)"(?=[^\S\r\n\u2028\u2029]*(?:[,\r\n\u2028\u2029]|$))|([^,\r\n\u2028\u2029]+))/gu,
    ),
    ([, quoted, plain]) => (quoted === undefined ? plain : quoted.replaceAll('""', '"')).trim(),
  ).filter(Boolean)
}

// Quoting keeps punctuation in rules created with the previous line-based editor.
function formatAlias(alias: string) {
  return /,|^"/u.test(alias.trim()) ? '"' + alias.replaceAll('"', '""') + '"' : alias
}

export function Vocabulary({
  s,
  value,
  onChange,
}: {
  s: Snapshot
  value: VocabularyEntry[]
  onChange: (value: VocabularyEntry[]) => void
}) {
  const termInput = useRef<HTMLInputElement>(null)
  const [editing, setEditing] = useState<number>()
  const [sampling, setSampling] = useState(false)
  const item = editing === undefined ? undefined : value[editing]

  function close() {
    if (!sampling) setEditing(undefined)
  }

  return (
    <section className="settings-vocabulary">
      <VocabularyForm
        s={s}
        sampling={sampling}
        setSampling={setSampling}
        termInput={termInput}
        full={value.length >= vocabularyLimits.entries}
        save={(entry) => {
          const next = [...value, entry]
          if (!validateVocabulary(next)) return false
          onChange(next)
          return true
        }}
      />
      <div className="vocabulary-saved">
        <h2>{t('Сохранённые слова', 'Saved words')}</h2>
        {value.length ? (
          <ul className="vocabulary-entries" aria-label={t('Сохранённые слова', 'Saved words')}>
            {value.map((entry, index) => (
              <li key={index}>
                <div>
                  <strong>{entry.term}</strong>
                  <small>{entry.aliases.join(' · ')}</small>
                </div>
                <IconButton
                  label={t('Изменить', 'Edit') + ' ' + entry.term}
                  disabled={sampling}
                  onClick={() => setEditing(index)}
                >
                  <Pencil size={16} />
                </IconButton>
                <IconButton
                  label={t('Удалить', 'Remove') + ' ' + entry.term}
                  disabled={sampling}
                  onClick={() => {
                    onChange(value.filter((_, position) => position !== index))
                    termInput.current?.focus({ preventScroll: true })
                  }}
                >
                  <Trash2 size={16} />
                </IconButton>
              </li>
            ))}
          </ul>
        ) : (
          <p className="hint">{t('В словаре пока нет слов.', 'The dictionary is empty.')}</p>
        )}
      </div>
      {item && (
        <Modal title={t('Изменить слово', 'Edit word')} close={close}>
          <VocabularyForm
            s={s}
            initial={item}
            sampling={sampling}
            setSampling={setSampling}
            cancel={close}
            save={(entry) => {
              const next = value.map((current, index) => (index === editing ? entry : current))
              if (!validateVocabulary(next)) return false
              onChange(next)
              close()
              return true
            }}
          />
        </Modal>
      )}
    </section>
  )
}

function VocabularyForm({
  s,
  initial,
  sampling,
  setSampling,
  termInput,
  full = false,
  save,
  cancel,
}: {
  s: Snapshot
  initial?: VocabularyEntry
  sampling: boolean
  setSampling: (sampling: boolean) => void
  termInput?: React.RefObject<HTMLInputElement | null>
  full?: boolean
  save: (entry: VocabularyEntry) => boolean
  cancel?: () => void
}) {
  const aliasesInput = useRef<HTMLTextAreaElement>(null)
  const [term, setTerm] = useState(initial?.term ?? '')
  const [aliases, setAliases] = useState(() => initial?.aliases.map(formatAlias).join(', ') ?? '')
  const [sampleLanguage, setSampleLanguage] = useState<'ru' | 'en'>('ru')
  const [sampleError, setSampleError] = useState('')
  const [sampleAdded, setSampleAdded] = useState(false)
  const [invalid, setInvalid] = useState(false)
  const model = vocabularyModel(s.models, [s.prefs.dictation, s.prefs.meeting], sampleLanguage)
  const sampleUnavailable = !model
    ? t('Скачайте локальную модель во вкладке «Голос».', 'Download a local model under Voice.')
    : s.mac && s.permissions.mic !== 'granted' && !s.verified.mic
      ? t(
          'Разрешите микрофон во вкладке «Клавиши и доступ».',
          'Allow microphone access under Shortcuts & access.',
        )
      : s.active || s.queue.length
        ? t('Дождитесь окончания записи и обработки.', 'Wait for recording and processing to finish.')
        : ''

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (sampling || full) return
    const saved = save({ term: term.trim(), aliases: parseAliases(aliases) })
    setInvalid(!saved)
    if (!saved || initial) return
    setTerm('')
    setAliases('')
    setSampleError('')
    setSampleAdded(false)
    termInput?.current?.focus()
  }

  async function sample() {
    setSampling(true)
    setSampleError('')
    setSampleAdded(false)
    try {
      const phrase = await call<string>(
        { op: 'vocabularySample', language: sampleLanguage },
        setSampleError,
      )
      if (phrase) {
        setAliases((previous) =>
          parseAliases(previous).some((alias) => aliasKey(alias) === aliasKey(phrase))
            ? previous
            : [previous.trim(), formatAlias(phrase)].filter(Boolean).join(', '),
        )
        setInvalid(false)
        setSampleAdded(true)
        aliasesInput.current?.focus()
      }
    } finally {
      setSampling(false)
    }
  }

  return (
    <form className={'vocabulary-editor' + (initial ? ' vocabulary-edit' : '')} onSubmit={submit}>
      <div className="vocabulary-fields">
        <label className="field">
          {t('Написание', 'Preferred spelling')}
          <input
            ref={termInput}
            data-initial-field={initial ? '' : undefined}
            autoComplete="off"
            maxLength={vocabularyLimits.length}
            placeholder="Figma"
            value={term}
            onChange={(event) => {
              setTerm(event.target.value)
              setInvalid(false)
            }}
          />
        </label>
        <label className="field">
          {t('Варианты через запятую', 'Comma-separated variants')}
          <textarea
            ref={aliasesInput}
            rows={1}
            maxLength={8192}
            spellCheck={false}
            placeholder={t('фигма, в фигме', 'fig mah, fig ma')}
            value={aliases}
            onChange={(event) => {
              setAliases(event.target.value)
              setInvalid(false)
            }}
          />
        </label>
        {!initial && (
          <button type="submit" className="primary" disabled={sampling || full}>
            <Plus size={16} aria-hidden="true" />
            {t('Добавить', 'Add')}
          </button>
        )}
      </div>
      <details className="vocabulary-sample-details">
        <summary>
          <ChevronRight size={14} />
          {t('Голосовой образец', 'Voice sample')}
        </summary>
        <div className="vocabulary-sample">
          <Select
            aria-label={t('Язык голосового образца', 'Sample language')}
            value={sampleLanguage}
            disabled={sampling}
            onChange={(event) => {
              setSampleLanguage(event.target.value === 'en' ? 'en' : 'ru')
              setSampleError('')
              setSampleAdded(false)
            }}
          >
            <option value="ru">{t('Русский', 'Russian')}</option>
            <option value="en">{t('Английский', 'English')}</option>
          </Select>
          <button
            className="secondary"
            type="button"
            disabled={sampling || !!sampleUnavailable || full}
            onClick={() => void sample()}
          >
            {sampling ? <Spinner size={16} /> : <Mic size={16} />}
            {sampling
              ? t('Запись и распознавание…', 'Recording and transcribing…')
              : t('Произнести', 'Speak')}
          </button>
        </div>
        <small className={sampleError ? 'failed' : undefined} role="status">
          {sampling
            ? t(
                'Произнесите вариант. Длина образца — до 3 секунд.',
                'Say the variant. The sample lasts up to 3 seconds.',
              )
            : sampleError ||
              sampleUnavailable ||
              (sampleAdded
                ? t('Проверьте распознанный вариант.', 'Review the recognized variant.')
                : t(
                    'Образец распознаётся локально. Сохраняется только текст.',
                    'The sample is transcribed locally. Only text is saved.',
                  ))}
        </small>
      </details>
      {(full || invalid) && (
        <small role="alert" className="failed">
          {full
            ? t('В словаре уже 300 слов.', 'The dictionary already contains 300 words.')
            : t(
                'Укажите написание и от 1 до 20 уникальных вариантов длиной до 120 знаков. Варианты не должны повторяться в словаре.',
                'Enter a spelling and 1 to 20 variants of up to 120 characters. Each variant must be unique in the dictionary.',
              )}
        </small>
      )}
      {initial && (
        <div className="vocabulary-actions">
          <button type="button" className="secondary" disabled={sampling} onClick={cancel}>
            {t('Отмена', 'Cancel')}
          </button>
          <button type="submit" className="primary" disabled={sampling}>
            {t('Применить', 'Apply')}
          </button>
        </div>
      )}
    </form>
  )
}
