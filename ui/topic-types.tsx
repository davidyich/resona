import { useId, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { Check, Merge, Pencil, Plus, Search, Trash2 } from 'lucide-react'
import type { Snapshot } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { analysisTypes, maxCustomType, normalizeTopicText } from '../desktop/objects'
import {
  canReclassify,
  defaultTopicIcon,
  nameIssue,
  maxTypeDescription,
  typeCatalog,
  topicColors,
  type CatalogType,
  type TopicStyle,
  type TopicTypeChange,
} from '../desktop/topic-types'
import { call, IconButton, Modal } from './common'
import { Select } from './controls'
import { topicIcons } from './topic-icons'
import { TopicSymbol, typeSelectIcons } from './topic-symbol'

const colorNames = {
  accent: ['Цвет приложения', 'App accent'],
  gray: ['Серый', 'Gray'],
  red: ['Красный', 'Red'],
  orange: ['Оранжевый', 'Orange'],
  amber: ['Янтарный', 'Amber'],
  green: ['Зелёный', 'Green'],
  teal: ['Бирюзовый', 'Teal'],
  blue: ['Синий', 'Blue'],
  purple: ['Фиолетовый', 'Purple'],
  pink: ['Розовый', 'Pink'],
} as const

type View = { kind: 'edit'; item?: CatalogType } | { kind: 'merge' | 'remove'; item: CatalogType }

function navigateGrid(event: KeyboardEvent<HTMLDivElement>) {
  const buttons = Array.from(event.currentTarget.querySelectorAll('button'))
  const from = buttons.indexOf(event.target as HTMLButtonElement)
  if (from < 0) return
  const columns = buttons.filter((button) => button.offsetTop === buttons[0].offsetTop).length
  const to = {
    ArrowRight: from + 1,
    ArrowLeft: from - 1,
    ArrowDown: from + columns,
    ArrowUp: from - columns,
    Home: 0,
    End: buttons.length - 1,
  }[event.key]
  if (to === undefined) return
  event.preventDefault()
  buttons[to]?.focus()
}

function AppearanceEditor({
  item,
  types,
  styles,
  save,
  cancel,
  busy,
}: {
  item?: CatalogType
  types: CatalogType[]
  styles: TopicStyle[]
  save: (change: TopicTypeChange) => void
  cancel: () => void
  busy: boolean
}) {
  const current = styles.find((style) => style.key === item?.key)
  const descriptionId = useId()
  const [description, setDescription] = useState(current?.description ?? '')
  const [name, setName] = useState(item?.label ?? '')
  const [icon, setIcon] = useState(current?.icon ?? defaultTopicIcon(item?.key ?? 'custom'))
  const [color, setColor] = useState<TopicStyle['color']>(current?.color ?? 'accent')
  const [query, search] = useState('')
  const custom = !item || item.key.startsWith('custom:')
  const canDescribe = custom || analysisTypes.some((type) => type === item?.key)
  const issue = custom && name !== item?.label ? nameIssue(name, types, item?.key) : undefined
  const filter = normalizeTopicText(query).replaceAll('ё', 'е')
  const choices = topicIcons.filter(({ id, en, ru, keywords }) =>
    (id + ' ' + en + ' ' + ru + ' ' + keywords).toLowerCase().replaceAll('ё', 'е').includes(filter),
  )
  const selected = choices.find((option) => option.id === icon) ?? choices[0]
  const grid = useRef<HTMLDivElement>(null)
  const preview = { key: item?.key ?? 'custom', icon, color }
  return (
    <form
      className="type-editor"
      onSubmit={(event) => {
        event.preventDefault()
        if (!busy && !issue && (!custom || description.trim()))
          save({
            kind: 'save',
            source: item?.key,
            name: custom ? name : undefined,
            description: canDescribe ? description.trim() : undefined,
            icon,
            color,
          })
      }}
    >
      <div className="type-edit-fields">
        <div className="type-name">
          <TopicSymbol typeKey={preview.key} styles={[preview]} size={21} />
          {custom ? (
            <input
              autoFocus
              aria-label={t('Название типа', 'Type name')}
              maxLength={maxCustomType}
              value={name}
              aria-invalid={!!name && !!issue}
              onChange={(event) => setName(event.target.value)}
              placeholder={t('Название типа, например Компания', 'Type name, e.g. Company')}
            />
          ) : (
            <strong>{item.label}</strong>
          )}
        </div>
        {name && issue && <small role="alert">{issue}</small>}
        {canDescribe && (
          <TypeDescriptionField
            value={description}
            onChange={setDescription}
            required={custom}
            id={descriptionId}
          />
        )}
        <div
          className="type-colors"
          role="group"
          aria-label={t('Цвет', 'Color')}
          onKeyDown={navigateGrid}
        >
          {topicColors.map((option) => {
            const [ru, en] = colorNames[option]
            const label = t(ru, en)
            return (
              <button
                key={option}
                type="button"
                aria-label={label}
                data-hint={label}
                aria-pressed={option === color}
                tabIndex={option === color ? 0 : -1}
                onClick={() => setColor(option)}
                data-color={option}
              >
                <span>{option === color && <Check size={14} strokeWidth={3} />}</span>
              </button>
            )
          })}
        </div>
        <div className="type-icon-search">
          <Search size={16} aria-hidden />
          <input
            type="search"
            autoFocus={!custom}
            value={query}
            aria-label={t('Поиск иконок', 'Search icons')}
            placeholder={t('Поиск иконок', 'Search icons')}
            onChange={(event) => {
              search(event.target.value)
              grid.current?.scrollTo(0, 0)
            }}
            onKeyDown={(event) => {
              if (event.key === 'Enter' || event.key === 'ArrowDown') {
                event.preventDefault()
                if (event.key === 'Enter' && choices[0]) setIcon(choices[0].id)
                if (event.key === 'ArrowDown') grid.current?.querySelector('button')?.focus()
              }
            }}
          />
        </div>
        <div
          className="type-icons"
          ref={grid}
          role="group"
          aria-label={t('Иконка', 'Icon')}
          onKeyDown={navigateGrid}
        >
          {choices.map(({ id, Icon, ru, en }) => (
            <button
              type="button"
              key={id}
              aria-label={t(ru, en)}
              data-hint={t(ru, en)}
              data-color={color}
              tabIndex={id === selected?.id ? 0 : -1}
              aria-pressed={id === icon}
              onClick={() => setIcon(id)}
            >
              <Icon size={18} aria-hidden />
            </button>
          ))}
          {!choices.length && <p>{t('Иконок не найдено', 'No icons found')}</p>}
        </div>
      </div>
      <div className="actions">
        <button type="button" className="secondary" disabled={busy} onClick={cancel}>
          {t('Отмена', 'Cancel')}
        </button>
        <button
          type="submit"
          className="primary"
          disabled={!!issue || busy || (custom && !description.trim())}
        >
          {item ? t('Сохранить', 'Save') : t('Создать тип', 'Create type')}
        </button>
      </div>
    </form>
  )
}

export function TopicTypes({
  s,
  close,
  changed,
}: {
  s: Snapshot
  close: () => void
  changed?: (from: string, to: string, change: TopicTypeChange) => void
}) {
  const styles = s.prefs.topicStyles
  const types = useMemo(() => typeCatalog(s.entries, styles), [s.entries, styles])
  const [view, setView] = useState<View>()
  const [target, setTarget] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const revision = useRef(s.revision)
  function show(next?: View) {
    if (busy) return
    revision.current = s.revision
    setView(next)
    setTarget('')
    setError('')
  }
  async function save(change: TopicTypeChange) {
    if (busy) return
    setBusy(true)
    setError('')
    const saved = await call<boolean>(
      { op: 'changeTopicType', revision: revision.current, change },
      setError,
    )
    setBusy(false)
    if (saved) {
      if (change.source)
        changed?.(
          change.source,
          change.kind === 'merge'
            ? change.target
            : change.kind === 'remove'
              ? 'all'
              : change.name
                ? 'custom:' + normalizeTopicText(change.name)
                : change.source,
          change,
        )
      show()
    }
  }
  const title = !view
    ? t('Типы объектов', 'Object types')
    : view.kind === 'merge'
      ? t('Объединить типы', 'Merge types')
      : view.kind === 'remove'
        ? t('Удалить тип?', 'Delete type?')
        : view.item
          ? t('Изменить тип', 'Edit type')
          : t('Новый тип', 'New type')
  const source = view?.item
  const validTargets = types.filter((item) => item.key !== source?.key && canReclassify(item.key))
  return (
    <Modal
      title={title}
      close={() => {
        if (!busy) view ? show() : close()
      }}
    >
      <div className="type-manager">
        {!view ? (
          <>
            <div className="type-list">
              {types.map((item) => {
                const { key, label, count, pending } = item
                const removable = key.startsWith('custom:') && !count && !pending
                return (
                  <div key={key} className="type-row">
                    <button
                      type="button"
                      className="type-edit"
                      aria-label={t('Изменить тип', 'Edit type') + ' · ' + label}
                      onClick={() => show({ kind: 'edit', item })}
                    >
                      <TopicSymbol typeKey={key} styles={styles} size={18} />
                      <span>{label}</span>
                      <small>{count}</small>
                      <Pencil size={14} aria-hidden />
                    </button>
                    {removable ? (
                      <IconButton
                        label={t('Удалить тип', 'Delete type') + ' · ' + label}
                        onClick={() => show({ kind: 'remove', item })}
                      >
                        <Trash2 size={16} />
                      </IconButton>
                    ) : (
                      canReclassify(key) &&
                      count + pending > 0 && (
                        <IconButton
                          label={
                            t('Объединить с другим типом', 'Merge into another type') + ' · ' + label
                          }
                          onClick={() => show({ kind: 'merge', item })}
                        >
                          <Merge size={16} />
                        </IconButton>
                      )
                    )}
                  </div>
                )
              })}
            </div>
            <div className="actions">
              <button type="button" className="secondary" onClick={() => show({ kind: 'edit' })}>
                <Plus size={16} />
                {t('Новый тип', 'New type')}
              </button>
              <button type="button" className="primary" onClick={close}>
                {t('Готово', 'Done')}
              </button>
            </div>
          </>
        ) : view.kind === 'edit' ? (
          <AppearanceEditor
            item={view.item}
            styles={styles}
            types={types}
            save={save}
            cancel={() => show()}
            busy={busy}
          />
        ) : (
          <div className="type-transfer">
            <strong>
              <TopicSymbol typeKey={view.item.key} styles={styles} size={18} />
              {view.item.label}
            </strong>
            {view.kind === 'merge' ? (
              <>
                <Select
                  aria-label={t('Перенести в тип', 'Move to type')}
                  value={target}
                  onChange={(event) => setTarget(event.target.value)}
                  {...typeSelectIcons(styles, target)}
                >
                  <option value="" disabled>
                    {t('Перенести в тип…', 'Move to type…')}
                  </option>
                  {validTargets.map((item) => (
                    <option value={item.key} key={item.key}>
                      {item.label}
                    </option>
                  ))}
                </Select>
                <p>
                  {t(
                    `Объектов для переноса — ${view.item.count}, предложений — ${view.item.pending}. Источники и связи сохранятся.`,
                    `Objects to move — ${view.item.count}. Pending suggestions — ${view.item.pending}. Sources and links will be preserved.`,
                  )}{' '}
                  {view.item.key.startsWith('custom:')
                    ? t('Исходный тип исчезнет из списка.', 'The source type will be removed.')
                    : t(
                        'Встроенный тип останется доступен.',
                        'The built-in type will remain available.',
                      )}
                </p>
              </>
            ) : (
              <p>{t('Этот тип пока не используется.', 'This type is currently unused.')}</p>
            )}
            <div className="actions">
              <button type="button" className="secondary" disabled={busy} onClick={() => show()}>
                {t('Отмена', 'Cancel')}
              </button>
              {view.kind === 'merge' ? (
                <button
                  type="button"
                  className="primary"
                  disabled={busy || !validTargets.some((item) => item.key === target)}
                  onClick={() => save({ kind: 'merge', source: view.item.key, target })}
                >
                  {t('Объединить', 'Merge')}
                </button>
              ) : (
                <button
                  type="button"
                  className="primary danger"
                  disabled={busy}
                  onClick={() => save({ kind: 'remove', source: view.item.key })}
                >
                  {t('Удалить', 'Delete')}
                </button>
              )}
            </div>
          </div>
        )}
        {error && <small role="alert">{error}</small>}
      </div>
    </Modal>
  )
}

export function TypeDescriptionField({
  value,
  onChange,
  required,
  id,
}: {
  value: string
  onChange: (value: string) => void
  required: boolean
  id: string
}) {
  return (
    <label className="type-description" htmlFor={id}>
      <span>{t('Описание типа', 'Type description')}</span>
      <textarea
        id={id}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        rows={3}
        maxLength={maxTypeDescription}
        required={required}
        aria-label={t('Описание типа', 'Type description')}
        aria-describedby={id + '-hint'}
        placeholder={t(
          'Компании и бренды, например Яндекс и Apple.',
          'Companies and brands such as Apple and Google.',
        )}
      />
      <small id={id + '-hint'}>
        {t(
          'Опишите, какие слова и объекты распознавать при анализе.',
          'Describe which words and objects to recognize during analysis.',
        )}
      </small>
    </label>
  )
}
