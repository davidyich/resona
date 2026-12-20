import { useState } from 'react'
import { objectLabels } from '../desktop/domain'
import { locale, t } from '../desktop/i18n'
import { recipeTypes, validRecipes, type Recipe } from '../desktop/recipe-config'
import type { CatalogType } from '../desktop/topic-types'
import { Modal } from './common'
import { Select } from './controls'

const validTime = (time: string) => /^([01]\d|2[0-3]):[0-5]\d$/.test(time)
const validDays = (days: number) => Number.isInteger(days) && days >= 1 && days <= 366

function recipeIssue(recipe: Recipe) {
  if (!recipe.title.trim()) return t('Добавьте название рецепта.', 'Add a recipe name.')
  if (!recipe.prompt.trim()) return t('Добавьте инструкцию.', 'Add an instruction.')
  if (!recipe.types.length)
    return t('Выберите хотя бы один тип данных.', 'Choose at least one data type.')
  if (recipe.types.length > 200)
    return t('Выберите не больше 200 типов данных.', 'Choose up to 200 data types.')
  if (!validDays(recipe.days)) return t('Укажите от 1 до 366 дней.', 'Choose between 1 and 366 days.')
  if (!validTime(recipe.time)) return t('Укажите время в формате ЧЧ:ММ.', 'Enter time as HH:MM.')
  return ''
}

function Schedule({
  recipe,
  change,
}: {
  readonly recipe: Recipe
  readonly change: (patch: Partial<Recipe>) => void
}) {
  if (recipe.range === 'fixed') {
    const dates = new Intl.DateTimeFormat(locale(), { dateStyle: 'medium' })
    return (
      <div className="recipe-schedule">
        <p>
          {t('Сохранённый период', 'Saved period')} ·{' '}
          {dates.formatRange(new Date(recipe.from + 'T00:00:00'), new Date(recipe.to + 'T00:00:00'))}
        </p>
        <p className="hint">
          {t(
            'Этот рецепт запускается вручную. Чтобы настроить повтор, замените даты последними днями.',
            'Run this recipe manually, or switch to recent days to set up a schedule.',
          )}
        </p>
        <button
          type="button"
          className="secondary"
          onClick={() => change({ range: 'relative', from: '', to: '' })}
        >
          {t('Перейти на последние дни', 'Switch to recent days')}
        </button>
      </div>
    )
  }
  return (
    <div className="recipe-schedule">
      <div className="recipe-grid">
        <label>
          {t('Повторять', 'Repeat')}
          <Select
            aria-label={t('Повторять', 'Repeat')}
            value={recipe.repeat}
            onChange={(event) => {
              const repeat = event.target.value
              if (repeat === 'daily' || repeat === 'weekly' || repeat === 'manual')
                change({
                  repeat,
                  time: repeat === 'manual' && !validTime(recipe.time) ? '18:00' : recipe.time,
                })
            }}
          >
            <option value="manual">{t('Только вручную', 'Manual only')}</option>
            <option value="daily">{t('Каждый день', 'Daily')}</option>
            <option value="weekly">{t('Каждую неделю', 'Weekly')}</option>
          </Select>
        </label>
        {recipe.repeat === 'weekly' && (
          <label>
            {t('День недели', 'Weekday')}
            <Select
              aria-label={t('День недели', 'Weekday')}
              value={recipe.weekday}
              onChange={(event) => change({ weekday: Number(event.target.value) })}
            >
              {[1, 2, 3, 4, 5, 6, 0].map((day) => (
                <option key={day} value={day}>
                  {new Date(2026, 1, 1 + day).toLocaleDateString(locale(), { weekday: 'long' })}
                </option>
              ))}
            </Select>
          </label>
        )}
        {recipe.repeat !== 'manual' && (
          <label>
            {t('Местное время', 'Local time')}
            <input
              inputMode="numeric"
              aria-invalid={!validTime(recipe.time) || undefined}
              maxLength={5}
              placeholder="18:00"
              value={recipe.time}
              onChange={(event) => change({ time: event.target.value })}
            />
          </label>
        )}
      </div>
      {recipe.repeat !== 'manual' && (
        <p className="hint">
          {t(
            'Расписание работает, пока Resona открыта. При запуске приложение обработает последний пропущенный период.',
            'Schedules run while Resona is open. When you reopen it, it catches up on the latest missed period.',
          )}
        </p>
      )}
    </div>
  )
}

export function RecipeEditor({
  initial,
  catalog,
  existing,
  close,
  apply,
}: {
  readonly initial: Recipe
  readonly catalog: readonly CatalogType[]
  readonly existing: boolean
  readonly close: () => void
  readonly apply: (recipe: Recipe) => void
}) {
  const [recipe, setRecipe] = useState(initial)
  const change = (patch: Partial<Recipe>) => setRecipe((current) => ({ ...current, ...patch }))
  const issue = recipeIssue(recipe)
  const labels: Record<string, string> = {
    meeting: t('Встречи', 'Meetings'),
    note: t('Заметки', 'Notes'),
    ...objectLabels,
    ...Object.fromEntries(catalog.map((item) => [item.key, item.label])),
    custom: t('Все свои типы', 'All custom types'),
  }
  const removed = initial.types.filter((type) => type.startsWith('custom:') && !labels[type])
  for (const type of removed) labels[type] = t('Удалённый тип: ', 'Removed type: ') + type.slice(7)
  const choices = [...recipeTypes, ...Object.keys(labels).filter((key) => key.startsWith('custom:'))]
  function submit() {
    const changed =
      !existing ||
      initial.repeat !== recipe.repeat ||
      initial.time !== recipe.time ||
      initial.weekday !== recipe.weekday
    apply({ ...recipe, title: recipe.title.trim(), since: changed ? Date.now() : initial.since })
  }
  return (
    <Modal
      title={existing ? t('Изменить рецепт', 'Edit recipe') : t('Новый рецепт', 'New recipe')}
      close={close}
    >
      <div className="recipe-fields">
        <div className="recipe-basics">
          <label>
            {t('Название', 'Name')}
            <input
              data-initial-field
              maxLength={120}
              value={recipe.title}
              onFocus={(event) => event.target.select()}
              onChange={(event) => change({ title: event.target.value })}
            />
          </label>
          {recipe.range === 'relative' && (
            <label>
              {t('Последние дни', 'Recent days')}
              <input
                inputMode="numeric"
                aria-label={t('Количество дней', 'Number of days')}
                aria-invalid={!validDays(recipe.days) || undefined}
                maxLength={3}
                value={recipe.days || ''}
                onChange={(event) => {
                  if (/^\d*$/.test(event.target.value)) change({ days: Number(event.target.value) })
                }}
              />
            </label>
          )}
        </div>
        <label>
          {t('Инструкция', 'Instruction')}
          <textarea
            rows={3}
            maxLength={6000}
            value={recipe.prompt}
            onChange={(event) => change({ prompt: event.target.value })}
          />
        </label>
        <div className="recipe-sources">
          <strong>{t('Типы данных', 'Data types')}</strong>
          <div className="recipe-types" role="group" aria-label={t('Типы данных', 'Data types')}>
            {choices.map((type) => {
              const selected = recipe.types.includes(type)
              return (
                <button
                  key={type}
                  type="button"
                  className={selected ? 'primary' : 'secondary'}
                  aria-pressed={selected}
                  data-hint={labels[type]}
                  onClick={() =>
                    change({
                      types: selected
                        ? recipe.types.filter((x) => x !== type)
                        : [...recipe.types, type],
                    })
                  }
                >
                  <span>{labels[type]}</span>
                </button>
              )
            })}
          </div>
          <p className="hint">
            {t(
              'Для объектов важна дата записи. Рецепт не учитывает диктовки и результаты других рецептов.',
              'Objects use the recording date. Dictations and outputs from other recipes are excluded.',
            )}
          </p>
          {removed.some((type) => recipe.types.includes(type)) && (
            <p className="hint" role="status">
              {t(
                'Выберите актуальный тип данных и снимите удалённый фильтр.',
                'Choose a current data type and remove the deleted filter.',
              )}
            </p>
          )}
        </div>
        <Schedule recipe={recipe} change={change} />
      </div>
      {issue && (
        <p role="alert" className="failed">
          {issue}
        </p>
      )}
      <div className="actions">
        <button type="button" className="secondary" onClick={close}>
          {t('Отменить', 'Cancel')}
        </button>
        <button type="button" className="primary" disabled={!validRecipes([recipe])} onClick={submit}>
          {t('Готово', 'Done')}
        </button>
      </div>
    </Modal>
  )
}
