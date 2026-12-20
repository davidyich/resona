import { useEffect, useState } from 'react'
import { Search } from 'lucide-react'
import type { Snapshot } from '../desktop/domain'
import { topicName } from '../desktop/domain'
import type { SearchHit } from '../desktop/retrieval'
import { t } from '../desktop/i18n'
import { call, date, KindIcon, time } from './common'
import { TopicSymbol } from './topic-symbol'
import './search-results.css'

export function SearchResults({
  query,
  s,
  follow,
}: {
  query: string
  s: Snapshot
  follow: (hit: SearchHit) => void
}) {
  const [result, setResult] = useState<{ query: string; hits: SearchHit[] }>()
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    let active = true
    setResult(undefined)
    setFailed(false)
    void call<SearchHit[]>({ op: 'search', query, all: true }).then((hits) => {
      if (!active) return
      if (hits) setResult({ query, hits })
      else setFailed(true)
    })
    return () => {
      active = false
    }
  }, [query, s.entries, s.prefs.showObjects, s.prefs.showTasks, s.prefs.showDictations])
  const hits = result?.query === query ? result.hits : undefined
  const byId = new Map(s.entries.map((entry) => [entry.id, entry]))
  return (
    <section className="search-results" aria-label={t('Результаты поиска', 'Search results')}>
      <header className="search-results-heading">
        <h2>
          <Search size={20} />
          {query}
        </h2>
        <p role="status">
          {failed
            ? t('Не удалось выполнить поиск.', 'Search failed.')
            : !hits
              ? t('Ищем во всей библиотеке…', 'Searching the library…')
              : hits.length
                ? t('Найдено совпадений: ', 'Matches found: ') + hits.length
                : t('Совпадений нет. Попробуйте другое слово.', 'No matches. Try another word.')}
        </p>
      </header>
      <ul className="search-results-list">
        {hits?.map((hit, index) => {
          const entry = byId.get(hit.id)
          const object = entry?.objects.find((item) => item.id === hit.objectId)
          if (!entry) return null
          return (
            <li key={`${hit.id}:${hit.objectId ?? ''}:${index}`}>
              <button type="button" className="search-result" onClick={() => follow(hit)}>
                <strong>{hit.objectTitle || hit.title}</strong>
                <span className="search-result-snippet">{hit.snippet}</span>
                <span className="search-result-meta">
                  {object ? (
                    <>
                      <TopicSymbol
                        typeKey={object.type === 'custom' ? 'custom:' + object.customType : object.type}
                        styles={s.prefs.topicStyles}
                        size={14}
                      />
                      {object.type === 'custom' ? object.customType : topicName(object.type)}
                    </>
                  ) : (
                    <KindIcon entry={entry} focusImport={false} />
                  )}
                  {object && !entry.objectRecord && <span>{entry.title}</span>}
                  {!object && hit.field && (
                    <span>
                      {
                        {
                          title: t('Название', 'Title'),
                          description: t('Описание', 'Description'),
                          notes: t('Заметка', 'Note'),
                          recordingNotes: t('Заметки во время записи', 'Recording notes'),
                          transcript: t('Расшифровка', 'Transcript'),
                          object: '',
                        }[hit.field]
                      }
                    </span>
                  )}
                  <span>{date(entry.createdAt)}</span>
                  {!object && hit.at != null && <time>{time(hit.at)}</time>}
                </span>
              </button>
            </li>
          )
        })}
      </ul>
    </section>
  )
}
