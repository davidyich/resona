import { useState } from 'react'
import { Pencil, Plus, Play, Trash2 } from 'lucide-react'
import type { Entry, Preferences } from '../desktop/domain'
import type { Recipe } from '../desktop/recipe-config'
import { typeCatalog } from '../desktop/topic-types'
import { t } from '../desktop/i18n'
import { BetaBadge } from './beta-badge'
import { call, IconButton } from './common'
import { RecipeEditor } from './recipe-editor'
import { Spinner } from './spinner'
import './recipe-settings.css'

function newRecipe(): Recipe {
  return {
    id: crypto.randomUUID(),
    title: t('Новый рецепт', 'New recipe'),
    prompt: t(
      'Подготовь документ по материалам за выбранный период.',
      'Prepare a document using sources from the selected period.',
    ),
    types: ['meeting', 'note', 'task'],
    range: 'relative',
    days: 7,
    from: '',
    to: '',
    repeat: 'manual',
    time: '18:00',
    weekday: 5,
    since: Date.now(),
  }
}

export function RecipeSettings({
  prefs,
  patch,
  entries,
}: {
  readonly prefs: Preferences
  readonly patch: (value: Partial<Preferences>) => void
  readonly entries: Entry[]
}) {
  const [busy, setBusy] = useState<string>()
  const [result, setResult] = useState<{ id: string; message: string; error?: boolean }>()
  const [editing, edit] = useState<Recipe>()
  const { recipes } = prefs
  const existing = recipes.some((recipe) => recipe.id === editing?.id)
  function update(next: Recipe[]) {
    setResult(undefined)
    patch({ recipes: next })
    edit(undefined)
  }
  async function run(id: string) {
    setBusy(id)
    setResult(undefined)
    const failed = (message: string) => setResult({ id, message, error: true })
    try {
      if (!(await call<boolean>({ op: 'settings', prefs: { recipes } }, failed))) return
      if (await call<string>({ op: 'runRecipe', id }, failed))
        setResult({
          id,
          message: t(
            'Документ создан. Он доступен в разделе «Все записи».',
            'Document created. Find it in All recordings.',
          ),
        })
    } finally {
      setBusy(undefined)
    }
  }
  return (
    <>
      <h2 className="recipe-heading">
        {t('Рецепты ассистента', 'Assistant recipes')}
        <BetaBadge />
      </h2>
      <p className="hint">
        {t(
          'Запускайте рецепт вручную или по расписанию. Ассистент создаст заметку по вашей инструкции.',
          'Run a recipe yourself or on a schedule to create a note from your instructions.',
        )}
      </p>
      <div className="group recipe-settings">
        {recipes.map((recipe) => (
          <section
            className="recipe-card"
            key={recipe.id}
            aria-label={recipe.title}
            aria-busy={busy === recipe.id}
          >
            <div className="recipe-row">
              <button
                className="recipe-title"
                type="button"
                aria-haspopup="dialog"
                aria-label={t('Изменить рецепт', 'Edit recipe') + ' · ' + recipe.title}
                data-hint={recipe.title}
                disabled={!!busy}
                onClick={() => edit(recipe)}
              >
                <span>{recipe.title}</span>
                <Pencil size={15} aria-hidden />
              </button>
              <IconButton
                label={busy === recipe.id ? t('Выполняется…', 'Running…') : t('Запустить', 'Run')}
                disabled={!!busy}
                onClick={() => void run(recipe.id)}
              >
                {busy === recipe.id ? <Spinner size={15} /> : <Play size={15} />}
              </IconButton>
              <IconButton
                label={t('Удалить рецепт', 'Delete recipe')}
                disabled={!!busy}
                onClick={() => update(recipes.filter((r) => r.id !== recipe.id))}
              >
                <Trash2 size={15} />
              </IconButton>
            </div>
            {result?.id === recipe.id && (
              <p role={result.error ? 'alert' : 'status'} className={result.error ? 'failed' : 'good'}>
                {result.message}
              </p>
            )}
          </section>
        ))}
        <button
          className="secondary"
          type="button"
          aria-haspopup="dialog"
          disabled={!!busy || recipes.length >= 50}
          onClick={() => edit(newRecipe())}
        >
          <Plus size={15} />
          {t('Добавить рецепт', 'Add recipe')}
        </button>
      </div>
      {editing && (
        <RecipeEditor
          initial={editing}
          catalog={typeCatalog(entries, prefs.topicStyles)}
          existing={existing}
          close={() => edit(undefined)}
          apply={(recipe) =>
            update(
              existing ? recipes.map((r) => (r.id === recipe.id ? recipe : r)) : [...recipes, recipe],
            )
          }
        />
      )}
    </>
  )
}
