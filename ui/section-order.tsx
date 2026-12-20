import { useState } from 'react'
import { GripVertical } from 'lucide-react'
import { sectionFlags, visibleSections, type LibrarySection, type Preferences } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { BetaBadge } from './beta-badge'
import { Toggle } from './common'

export function SectionOrder({
  prefs,
  patch,
}: {
  prefs: Preferences
  patch: (p: Partial<Preferences>) => void
}) {
  const [dragging, drag] = useState<LibrarySection>()
  const [over, hover] = useState<LibrarySection>()
  const visible = visibleSections(prefs)
  const hidden = prefs.sectionOrder.filter((id) => !visible.includes(id))
  const labels = {
    all: [
      t('Все записи', 'All recordings'),
      t('Встречи и голосовые заметки', 'Meetings and voice notes'),
    ],
    dictation: [
      t('Диктовки', 'Dictations'),
      t('Горячие клавиши работают и без вкладки.', 'Shortcuts work even when hidden.'),
    ],
    vocabulary: [
      t('Словарь', 'Dictionary'),
      t('Написание имён и терминов.', 'Preferred spelling for names and terms.'),
    ],
    calendar: [
      t('Календарь', 'Calendar'),
      t(
        'Записи и события на шкале дня или недели.',
        'Recordings and events on a daily or weekly timeline.',
      ),
    ],
    tasks: [
      t('Задачи', 'Tasks'),
      t(
        'Ручные задачи и поручения из записей.',
        'Add tasks yourself or extract action items from recordings with AI analysis.',
      ),
    ],
    objects: [
      t('Расширенные объекты', 'Advanced objects'),
      t(
        'Люди, проекты, термины, факты, свои типы и связи между ними.',
        'People, projects, terms, facts, custom types, and their relationships.',
      ),
    ],
  }
  function move(id: LibrarySection, to: number) {
    const from = visible.indexOf(id)
    if (from < 0 || to < 0 || to >= visible.length || from === to) return
    const next = visible.slice()
    next.splice(from, 1)
    next.splice(to, 0, id)
    // Keep hidden slots in place, so enabling a section restores its old position.
    let cursor = 0
    patch({
      sectionOrder: prefs.sectionOrder.map((section) =>
        hidden.includes(section) ? section : next[cursor++],
      ),
    })
  }
  function clear() {
    drag(undefined)
    hover(undefined)
  }
  function render(id: LibrarySection) {
    const i = visible.indexOf(id)
    const active = i >= 0
    const movable = active && visible.length > 1
    const [title, description] = labels[id]
    const flag = id === 'all' ? undefined : sectionFlags[id]
    return (
      <div
        key={id}
        className="row section-choice"
        data-dragging={dragging === id}
        data-drop={
          dragging && over === id && dragging !== id
            ? visible.indexOf(dragging) < i
              ? 'after'
              : 'before'
            : undefined
        }
        onDragOver={(event) => {
          if (!dragging || !active) return
          event.preventDefault()
          event.dataTransfer.dropEffect = 'move'
          hover(id)
        }}
        onDrop={(event) => {
          if (!dragging || !active) return
          event.preventDefault()
          event.stopPropagation()
          move(dragging, i)
          clear()
        }}
      >
        {movable && (
          <div
            className="section-grip"
            draggable
            aria-hidden="true"
            onDragStart={(event) => {
              event.dataTransfer.setData('application/x-resona-section', id)
              event.dataTransfer.effectAllowed = 'move'
              event.dataTransfer.setDragImage(event.currentTarget.parentElement!, 14, 25)
              drag(id)
            }}
            onDragEnd={clear}
          >
            <GripVertical size={16} />
          </div>
        )}
        <span>
          <strong>
            {title}
            {id === 'objects' && <BetaBadge />}
          </strong>
          <small>{description}</small>
        </span>
        {flag ? (
          <Toggle label={title} checked={active} onChange={(value) => patch({ [flag]: value })} />
        ) : (
          <div className="section-fixed" data-hint={t('Всегда в меню', 'Always visible')} />
        )}
      </div>
    )
  }
  return (
    <>
      <div className="settings-title">
        <h2>{t('В боковом меню', 'In the sidebar')}</h2>
        {visible.length > 1 && (
          <p className="section-hint">
            {t('Перетащите, чтобы изменить порядок.', 'Drag the handles to reorder sections.')}
          </p>
        )}
      </div>
      <div className="group section-choices">{visible.map(render)}</div>
      {!!hidden.length && (
        <>
          <h2>{t('Скрытые разделы', 'Hidden sections')}</h2>
          <div className="group">{hidden.map(render)}</div>
        </>
      )}
    </>
  )
}
