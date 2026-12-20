import { useState } from 'react'
import { BetaBadge } from './beta-badge'
import { Play } from 'lucide-react'
import type { Recipe } from '../desktop/recipe-config'
import { t } from '../desktop/i18n'
import { call, Modal } from './common'
import { Spinner } from './spinner'

export function AssistantRecipes({
  recipes,
  close,
  created,
}: {
  readonly recipes: Recipe[]
  readonly close: () => void
  readonly created: (entryId: string, title: string) => void
}) {
  const [busy, wait] = useState<string>()
  const [error, fail] = useState('')
  const title = t('Рецепты ассистента', 'Assistant recipes')
  return (
    <Modal
      title={title}
      header={
        <h2>
          {title}
          <BetaBadge />
        </h2>
      }
      close={close}
    >
      <div className="assistant-recipes">
        <p className="hint">
          {t(
            'Рецепт создаст заметку по сохранённой инструкции. Изменить инструкции, источники и расписание можно в настройках анализа.',
            'A recipe creates a note from saved instructions. Edit instructions, sources and schedules in Analysis settings.',
          )}
        </p>
        {recipes.length ? (
          recipes.map((recipe) => (
            <button
              key={recipe.id}
              className="secondary assistant-recipe"
              disabled={!!busy}
              onClick={async () => {
                wait(recipe.id)
                fail('')
                const id = await call<string>({ op: 'runRecipe', id: recipe.id }, fail)
                wait(undefined)
                if (id) {
                  created(id, recipe.title)
                  close()
                }
              }}
            >
              {busy === recipe.id ? <Spinner size={16} /> : <Play size={16} />}
              <span>{recipe.title}</span>
            </button>
          ))
        ) : (
          <p>{t('Добавьте рецепт в настройках анализа.', 'Add a recipe in Analysis settings.')}</p>
        )}
        {error && (
          <p className="failed" role="alert">
            {error}
          </p>
        )}
      </div>
    </Modal>
  )
}
