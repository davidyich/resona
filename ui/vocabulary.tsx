import { useRef, useState, type FormEvent } from 'react'
import { Pencil, Plus, Trash2 } from 'lucide-react'
import { t } from '../desktop/i18n'
import { validateVocabulary, vocabularyLimits, type VocabularyEntry } from '../desktop/vocabulary'
import { IconButton, Modal } from './common'
import './vocabulary.css'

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
  value,
  onChange,
}: {
  value: VocabularyEntry[]
  onChange: (value: VocabularyEntry[]) => void
}) {
  const termInput = useRef<HTMLInputElement>(null)
  const [editing, setEditing] = useState<number>()
  const item = editing === undefined ? undefined : value[editing]

  function close() {
    setEditing(undefined)
  }

  return (
    <section className="settings-vocabulary">
      <VocabularyForm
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
                  onClick={() => setEditing(index)}
                >
                  <Pencil size={16} />
                </IconButton>
                <IconButton
                  label={t('Удалить', 'Remove') + ' ' + entry.term}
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
            initial={item}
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
  initial,
  termInput,
  full = false,
  save,
  cancel,
}: {
  initial?: VocabularyEntry
  termInput?: React.RefObject<HTMLInputElement | null>
  full?: boolean
  save: (entry: VocabularyEntry) => boolean
  cancel?: () => void
}) {
  const [term, setTerm] = useState(initial?.term ?? '')
  const [aliases, setAliases] = useState(() => initial?.aliases.map(formatAlias).join(', ') ?? '')
  const [invalid, setInvalid] = useState(false)

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (full) return
    const saved = save({ term: term.trim(), aliases: parseAliases(aliases) })
    setInvalid(!saved)
    if (!saved || initial) return
    setTerm('')
    setAliases('')
    termInput?.current?.focus()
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
          <button type="submit" className="primary" disabled={full}>
            <Plus size={16} aria-hidden="true" />
            {t('Добавить', 'Add')}
          </button>
        )}
      </div>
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
          <button type="button" className="secondary" onClick={cancel}>
            {t('Отмена', 'Cancel')}
          </button>
          <button type="submit" className="primary">
            {t('Применить', 'Apply')}
          </button>
        </div>
      )}
    </form>
  )
}
