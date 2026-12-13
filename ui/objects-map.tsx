import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Maximize, Minus, Plus } from 'lucide-react'
import type { Topic, TopicType } from '../desktop/domain'
import type { TopicGroup } from '../desktop/objects'
import { t } from '../desktop/i18n'
import { IconButton } from './common'
import './objects-map.css'

type MapProps = {
  groups: TopicGroup[]
  inspect: (key: string) => void
  label: (topic: Topic) => string
}

function weight(node: TopicGroup) {
  return Math.log2(node.occurrences.length + node.links.size)
}

export function ObjectCloud({ groups, inspect, label }: MapProps) {
  const container = useRef<HTMLElement>(null)
  const [width, setWidth] = useState(0)
  useLayoutEffect(() => {
    const observer = new ResizeObserver(([{ contentRect }]) => setWidth(contentRect.width))
    setWidth(container.current!.clientWidth)
    observer.observe(container.current!)
    return () => observer.disconnect()
  }, [])
  const rows = useMemo(() => {
    const ctx = document.createElement('canvas').getContext('2d')!
    const family = getComputedStyle(document.documentElement).fontFamily
    const words = groups
      .map((node) => {
        const score = weight(node)
        const fontSize = Math.min(34, 16 + score * 5)
        ctx.font = (score >= 2 ? 640 : 500) + ' ' + fontSize + 'px ' + family
        return {
          node,
          score,
          fontSize,
          width: Math.ceil(ctx.measureText(node.primary.topic.title).width) + 24,
        }
      })
      .sort((a, b) => b.score - a.score || b.width - a.width)
    // Pack the largest labels at the centre, then add shorter rows above and below.
    const total = words.reduce((sum, word) => sum + word.width, 0)
    const span = Math.min(width || 600, Math.max(360, Math.sqrt(total * 165)))
    const rows: (typeof words)[] = []
    let used = 0
    for (const word of words) {
      const remaining = span * Math.max(0.58, 1 - rows.length * 0.08) - used
      if (!rows.length || word.width > remaining) {
        rows.push([])
        used = 0
      }
      const row = rows.at(-1)!
      if (row.length % 2) row.unshift(word)
      else row.push(word)
      used += word.width
    }
    return rows
      .filter((_, i) => i % 2)
      .reverse()
      .concat(rows.filter((_, i) => i % 2 === 0))
  }, [width, groups])
  return (
    <section ref={container} className="object-cloud" aria-label={t('Облако объектов', 'Object cloud')}>
      {rows.map((row, i) => (
        <div key={i}>
          {row.map(({ node, score, fontSize }) => {
            const { topic } = node.primary
            return (
              <button
                key={node.key}
                type="button"
                onClick={() => inspect(node.key)}
                data-weight={score >= 2 ? 'large' : score > 0 ? 'medium' : 'small'}
                data-hint={topic.title + ' · ' + label(topic)}
                aria-label={topic.title + ' · ' + label(topic)}
                style={{ fontSize }}
              >
                {topic.title}
              </button>
            )
          })}
        </div>
      ))}
    </section>
  )
}

type Point = { x: number; y: number }
type Node = Point & { group: TopicGroup }

// Walk a hexagonal grid from the centre out. Each slot fits a two-line title
// and its type without collisions, even when a hub has dozens of neighbours.
function* slots(): Generator<Point> {
  yield { x: 0, y: 0 }
  const directions = [
    [-1, 1],
    [-1, 0],
    [0, -1],
    [1, -1],
    [1, 0],
    [0, 1],
  ]
  for (let radius = 1; ; radius++) {
    let q = radius,
      r = 0
    for (const [dq, dr] of directions) {
      for (let i = 0; i < radius; i++) {
        yield { x: (q + r / 2) * 186, y: r * 104 }
        q += dq
        r += dr
      }
    }
  }
}

function layout(groups: TopicGroup[]) {
  const visible = new Map(groups.map((group) => [group.key, group]))
  const visited = new Set<string>()
  const solo: TopicGroup[] = []
  const nodes = new Map<string, Node>()
  const widthGoal = Math.max(580, Math.sqrt(groups.length * 186 * 104 * 1.65))
  let left = 0,
    top = 0,
    width = 0,
    height = 0
  for (const root of [...groups].sort((a, b) => b.links.size - a.links.size)) {
    if (visited.has(root.key)) continue
    const queue = [root]
    visited.add(root.key)
    for (const group of queue) {
      for (const key of group.links) {
        const target = visible.get(key)
        if (!target || visited.has(key)) continue
        visited.add(key)
        queue.push(target)
      }
    }
    if (queue.length === 1) {
      solo.push(root)
      continue
    }
    const grid = slots()
    const cluster = queue.map((group, i) => {
      const count = queue.length - 1
      if (count < 3 || count > 15) return { group, ...(grid.next().value as Point) }
      if (!i) return { group, x: 0, y: 0 }
      const angle = (2 * Math.PI * (i - 1)) / count - Math.PI / 2
      const radius = Math.max(1.15, count / 5.2)
      return { group, x: Math.cos(angle) * radius * 186, y: Math.sin(angle) * radius * 104 }
    })
    let minX = 0,
      maxX = 0,
      minY = 0,
      maxY = 0
    for (const { x, y } of cluster) {
      minX = Math.min(minX, x)
      maxX = Math.max(maxX, x)
      minY = Math.min(minY, y)
      maxY = Math.max(maxY, y)
    }
    const w = maxX - minX + 186
    if (left && left + w > widthGoal) {
      left = 0
      top = height + 24
    }
    for (const { x, y, group } of cluster) {
      nodes.set(group.key, { group, x: left + x - minX + 93, y: top + y - minY + 52 })
    }
    width = Math.max(width, left + w)
    height = Math.max(height, top + maxY - minY + 104)
    left += w + 24
  }
  const cols = Math.min(solo.length, Math.max(1, Math.floor((width || widthGoal) / 186)))
  width = Math.max(width, cols * 186)
  if (solo.length && height) height += 24
  solo.forEach((group, i) => {
    const row = Math.floor(i / cols)
    const rowSize = Math.min(cols, solo.length - row * cols)
    const x = (width - rowSize * 186) / 2 + (i % cols) * 186 + 93
    nodes.set(group.key, { group, x, y: height + row * 104 + 52 })
  })
  if (cols) height += Math.ceil(solo.length / cols) * 104
  const edges: [Node, Node][] = []
  for (const node of nodes.values()) {
    for (const key of node.group.links) {
      const other = nodes.get(key)
      if (other && key > node.group.key) edges.push([node, other])
    }
  }
  return { nodes: [...nodes.values()], edges, width, height }
}

export function ObjectGraph({
  groups,
  inspect,
  label,
  icons,
}: MapProps & {
  icons: Record<TopicType, typeof Plus>
}) {
  const graph = useMemo(() => layout(groups), [groups])
  const viewport = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })
  const [zoom, setZoom] = useState<number | 'fit'>()
  const [focus, setFocus] = useState('')
  useLayoutEffect(() => {
    const observer = new ResizeObserver(([{ contentRect }]) => setSize(contentRect))
    observer.observe(viewport.current!)
    return () => observer.disconnect()
  }, [])
  const fit = Math.min(1, size.width / graph.width, size.height / graph.height) || 1
  const scale = zoom === 'fit' ? fit : (zoom ?? Math.max(0.85, fit))
  const center = useRef<Point | undefined>(undefined)
  function changeZoom(next: number | 'fit') {
    const view = viewport.current!
    center.current = {
      x: (view.scrollLeft + view.clientWidth / 2) / Math.max(view.clientWidth, graph.width * scale),
      y: (view.scrollTop + view.clientHeight / 2) / Math.max(view.clientHeight, graph.height * scale),
    }
    setZoom(next)
  }
  useLayoutEffect(() => {
    const view = viewport.current!
    const point = center.current
    if (!point) return
    view.scrollTo(
      point.x * graph.width * scale - view.clientWidth / 2,
      point.y * graph.height * scale - view.clientHeight / 2,
    )
    center.current = undefined
  }, [zoom, graph, scale])
  const selected = focus && graph.nodes.find((n) => n.group.key === focus)
  const hint = t('Показать весь граф', 'Fit graph')
  return (
    <section className="object-graph" aria-label={t('Граф объектов', 'Object graph')}>
      <div className="object-graph-tools">
        <IconButton
          label={t('Уменьшить', 'Zoom out')}
          disabled={scale <= fit}
          onClick={() => changeZoom(Math.max(fit, scale / 1.25))}
        >
          <Minus size={15} />
        </IconButton>
        <button
          type="button"
          data-hint={t('Исходный размер', 'Actual size')}
          onClick={() => changeZoom(1)}
        >
          {Math.round(scale * 100)}%
        </button>
        <IconButton
          label={t('Увеличить', 'Zoom in')}
          disabled={scale >= 2}
          onClick={() => changeZoom(Math.min(2, scale * 1.25))}
        >
          <Plus size={15} />
        </IconButton>
        <IconButton label={hint} onClick={() => changeZoom('fit')}>
          <Maximize size={15} />
        </IconButton>
      </div>
      <div ref={viewport} className="object-graph-viewport" tabIndex={0}>
        <div
          className="object-graph-bounds"
          style={{ width: graph.width * scale, height: graph.height * scale }}
        >
          <div
            className="object-graph-world"
            style={{ width: graph.width, height: graph.height, transform: 'scale(' + scale + ')' }}
          >
            <svg width={graph.width} height={graph.height} aria-hidden="true">
              {graph.edges.map(([a, b]) => (
                <line
                  key={JSON.stringify([a.group.key, b.group.key])}
                  x1={a.x}
                  y1={a.y}
                  x2={b.x}
                  y2={b.y}
                  data-highlight={selected === a || selected === b}
                  vectorEffect="non-scaling-stroke"
                />
              ))}
            </svg>
            {graph.nodes.map(({ group, x, y }) => {
              const { topic } = group.primary
              const Icon = icons[topic.type]
              return (
                <button
                  key={group.key}
                  type="button"
                  className="object-graph-node"
                  style={{ left: x - 78, top: y - 36 }}
                  data-hint={topic.title + ' · ' + label(topic)}
                  data-linked={!!selected && selected.group.links.has(group.key)}
                  onPointerEnter={() => setFocus(group.key)}
                  onPointerLeave={() => setFocus('')}
                  onFocus={() => setFocus(group.key)}
                  onBlur={() => setFocus('')}
                  onClick={() => inspect(group.key)}
                >
                  <span>
                    <Icon size={14} />
                    {label(topic)}
                  </span>
                  <strong>{topic.title}</strong>
                </button>
              )
            })}
          </div>
        </div>
      </div>
    </section>
  )
}
