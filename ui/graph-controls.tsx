import { useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { Maximize, Minus, Plus, SlidersHorizontal } from 'lucide-react'
import { t } from '../desktop/i18n'
import { IconButton, Toggle } from './common'
import { Select } from './controls'
import type { GraphOptions } from './graph-layout'

export function GraphControls({
  scale,
  zoom,
  fit,
  options,
  change,
}: {
  readonly scale: number
  readonly zoom: (value: number) => void
  readonly fit: () => void
  readonly options: GraphOptions
  readonly change: (value: GraphOptions) => void
}) {
  const [open, expand] = useState(false)
  const panel = useRef<HTMLDivElement>(null),
    button = useRef<HTMLButtonElement>(null)
  useLayoutEffect(() => {
    const menu = panel.current,
      anchor = button.current
    if (!open || !menu || !anchor) return
    menu.showPopover()
    const place = () => {
      const rect = anchor.getBoundingClientRect()
      menu.style.left =
        Math.max(8, Math.min(innerWidth - menu.offsetWidth - 8, rect.right - menu.offsetWidth)) + 'px'
      menu.style.top = Math.max(8, rect.top - menu.offsetHeight - 8) + 'px'
    }
    place()
    window.addEventListener('resize', place)
    return () => {
      window.removeEventListener('resize', place)
      if (menu.matches(':popover-open')) menu.hidePopover()
    }
  }, [open])
  return (
    <div
      className="object-graph-tools rs-control"
      role="toolbar"
      aria-label={t('Управление графом', 'Graph controls')}
    >
      <IconButton
        label={t('Уменьшить', 'Zoom out')}
        disabled={scale <= 0.02}
        onClick={() => zoom(scale / 1.25)}
      >
        <Minus size={14} />
      </IconButton>
      <button
        className="graph-scale"
        onClick={() => zoom(1)}
        aria-label={t('Исходный размер', 'Actual size')}
      >
        {Math.round(scale * 100)}%
      </button>
      <IconButton
        label={t('Увеличить', 'Zoom in')}
        disabled={scale >= 3}
        onClick={() => zoom(scale * 1.25)}
      >
        <Plus size={14} />
      </IconButton>
      <IconButton label={t('Показать весь граф', 'Fit graph')} onClick={fit}>
        <Maximize size={14} />
      </IconButton>
      <button
        ref={button}
        className="icon"
        aria-label={t('Вид графа', 'Graph appearance')}
        aria-haspopup="dialog"
        aria-expanded={open}
        data-hint={t('Вид графа', 'Graph appearance')}
        onClick={() => expand(!open)}
      >
        <SlidersHorizontal size={15} />
      </button>
      {open &&
        // Keep the popup outside the dock, inside the library's menu blur host.
        createPortal(
          <div className="rs-control graph-options-host">
            <div
              ref={panel}
              popover="auto"
              role="dialog"
              aria-label={t('Вид графа', 'Graph appearance')}
              className="rs-popover graph-options"
              onToggle={(event) => {
                if (event.target === event.currentTarget && event.newState === 'closed') expand(false)
              }}
            >
              <strong>{t('Вид графа', 'Graph appearance')}</strong>
              <label>
                <span>{t('Длина связей', 'Link distance')}</span>
                <Select
                  aria-label={t('Длина связей', 'Link distance')}
                  value={options.distance}
                  onChange={(event) => change({ ...options, distance: Number(event.target.value) })}
                >
                  <option value={190}>{t('Короткие', 'Short')}</option>
                  <option value={230}>{t('Средние', 'Medium')}</option>
                  <option value={330}>{t('Длинные', 'Long')}</option>
                </Select>
              </label>
              <label>
                <span>{t('Отталкивание', 'Repulsion')}</span>
                <Select
                  aria-label={t('Отталкивание', 'Repulsion')}
                  value={options.repulsion}
                  onChange={(event) => change({ ...options, repulsion: Number(event.target.value) })}
                >
                  <option value={200}>{t('Слабое', 'Low')}</option>
                  <option value={650}>{t('Среднее', 'Medium')}</option>
                  <option value={1800}>{t('Сильное', 'High')}</option>
                </Select>
              </label>
              <div>
                <span>{t('Физика связей', 'Live physics')}</span>
                <Toggle
                  label={t('Физика связей', 'Live physics')}
                  checked={options.physics}
                  onChange={(physics) => change({ ...options, physics })}
                />
              </div>
              <div>
                <span>{t('Типы объектов', 'Object types')}</span>
                <Toggle
                  label={t('Типы объектов', 'Object types')}
                  checked={options.labels}
                  onChange={(labels) => change({ ...options, labels })}
                />
              </div>
              <div>
                <span>{t('Сетка', 'Grid')}</span>
                <Toggle
                  label={t('Сетка', 'Grid')}
                  checked={options.grid}
                  onChange={(grid) => change({ ...options, grid })}
                />
              </div>
            </div>
          </div>,
          document.getElementById('root')!,
        )}
    </div>
  )
}
