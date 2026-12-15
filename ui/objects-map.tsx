import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Hand, Maximize, Minus, Plus } from 'lucide-react'
import type { Topic, Preferences } from '../desktop/domain'
import { TopicSymbol } from './topic-symbol'
import { topicTypeKey, type TopicGroup } from '../desktop/objects'
import { t } from '../desktop/i18n'
import { IconButton } from './common'
import './objects-map.css'

type MapProps = {
  groups: TopicGroup[]
  inspect: (key: string) => void
  label: (topic: Topic) => string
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
  styles,
}: MapProps & {
  styles: Preferences['topicStyles']
}) {
  const graph = useMemo(() => layout(groups), [groups])
  const viewport = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })
  const [camera, setCamera] = useState({ x: 0, y: 0, scale: 1 })
  const [focus, setFocus] = useState('')
  const [hand, setHand] = useState(false)
  const [dragging, setDragging] = useState(false)
  const drag = useRef<{ x: number; y: number; start: Point; moved: boolean } | undefined>(undefined)
  const suppressClick = useRef(false)
  const scale = camera.scale
  const minScale = 0.02
  const maxScale = 3
  useLayoutEffect(() => {
    const observer = new ResizeObserver(([{ contentRect }]) => setSize(contentRect))
    observer.observe(viewport.current!)
    return () => observer.disconnect()
  }, [])
  function fitGraph() {
    const scale = Math.max(
      minScale,
      Math.min(1, (size.width - 40) / graph.width, (size.height - 90) / graph.height),
    )
    setCamera({
      x: (size.width - graph.width * scale) / 2,
      y: (size.height - 48 - graph.height * scale) / 2,
      scale,
    })
  }
  useLayoutEffect(() => {
    if (size.width && size.height) fitGraph()
  }, [graph, size.width, size.height])
  function changeZoom(next: number, anchor = { x: size.width / 2, y: size.height / 2 }) {
    setCamera((previous) => {
      const scale = Math.max(minScale, Math.min(maxScale, next))
      const ratio = scale / previous.scale
      return {
        x: anchor.x - (anchor.x - previous.x) * ratio,
        y: anchor.y - (anchor.y - previous.y) * ratio,
        scale,
      }
    })
  }
  useEffect(() => {
    const view = viewport.current!
    function wheel(event: WheelEvent) {
      event.preventDefault()
      if (event.ctrlKey || event.metaKey) {
        const rect = view.getBoundingClientRect()
        const anchor = { x: event.clientX - rect.left, y: event.clientY - rect.top }
        setCamera((previous) => {
          const scale = Math.max(
            minScale,
            Math.min(maxScale, previous.scale * Math.exp(-event.deltaY * 0.008)),
          )
          const ratio = scale / previous.scale
          return {
            x: anchor.x - (anchor.x - previous.x) * ratio,
            y: anchor.y - (anchor.y - previous.y) * ratio,
            scale,
          }
        })
      } else
        setCamera((previous) => ({
          ...previous,
          x: previous.x - event.deltaX,
          y: previous.y - event.deltaY,
        }))
    }
    view.addEventListener('wheel', wheel, { passive: false })
    return () => view.removeEventListener('wheel', wheel)
  }, [])
  const selected = focus && graph.nodes.find((n) => n.group.key === focus)
  const hint = t('Показать весь граф', 'Fit graph')
  return (
    <section className="object-graph" aria-label={t('Граф объектов', 'Object graph')}>
      <div
        className="object-graph-tools"
        role="toolbar"
        aria-label={t('Управление графом', 'Graph controls')}
      >
        <IconButton
          label={t('Перемещать холст', 'Pan canvas')}
          aria-pressed={hand}
          onClick={() => setHand(!hand)}
        >
          <Hand size={15} />
        </IconButton>
        <IconButton
          label={t('Уменьшить', 'Zoom out')}
          disabled={scale <= minScale}
          onClick={() => changeZoom(scale / 1.25)}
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
          disabled={scale >= maxScale}
          onClick={() => changeZoom(scale * 1.25)}
        >
          <Plus size={15} />
        </IconButton>
        <IconButton label={hint} onClick={fitGraph}>
          <Maximize size={15} />
        </IconButton>
      </div>
      <div
        ref={viewport}
        className="object-graph-viewport"
        tabIndex={0}
        data-hand={hand || undefined}
        data-dragging={dragging || undefined}
        aria-label={t(
          'Холст графа. Перетащите для перемещения; Control и прокрутка для масштаба.',
          'Graph canvas. Drag to pan; Control and scroll to zoom.',
        )}
        onPointerDown={(event) => {
          if (event.button !== 0 && event.button !== 1) return
          if (!hand && event.button !== 1 && (event.target as Element).closest('button')) return
          event.preventDefault()
          event.currentTarget.focus({ preventScroll: true })
          event.currentTarget.setPointerCapture(event.pointerId)
          suppressClick.current = false
          drag.current = { x: event.clientX, y: event.clientY, start: camera, moved: false }
          setDragging(true)
        }}
        onPointerMove={(event) => {
          const current = drag.current
          if (!current) return
          const x = event.clientX - current.x,
            y = event.clientY - current.y
          if (Math.abs(x) + Math.abs(y) > 3) current.moved = true
          setCamera((previous) => ({ ...previous, x: current.start.x + x, y: current.start.y + y }))
        }}
        onPointerUp={() => {
          suppressClick.current = !!drag.current?.moved || hand
          drag.current = undefined
          setDragging(false)
        }}
        onPointerCancel={() => {
          drag.current = undefined
          setDragging(false)
        }}
        onClickCapture={(event) => {
          if (suppressClick.current) {
            event.preventDefault()
            event.stopPropagation()
            suppressClick.current = false
          }
        }}
        onKeyDown={(event) => {
          if (event.target !== event.currentTarget) return
          const move = {
            ArrowLeft: [40, 0],
            ArrowRight: [-40, 0],
            ArrowUp: [0, 40],
            ArrowDown: [0, -40],
          }[event.key]
          if (move) {
            event.preventDefault()
            setCamera((previous) => ({ ...previous, x: previous.x + move[0], y: previous.y + move[1] }))
          } else if (event.key === '+' || event.key === '=') {
            event.preventDefault()
            changeZoom(scale * 1.25)
          } else if (event.key === '-') {
            event.preventDefault()
            changeZoom(scale / 1.25)
          } else if (event.key === '0') {
            event.preventDefault()
            fitGraph()
          }
        }}
      >
        <div
          className="object-graph-world"
          style={{
            width: graph.width,
            height: graph.height,
            transform: `translate(${camera.x}px, ${camera.y}px) scale(${scale})`,
          }}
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
                  <TopicSymbol typeKey={topicTypeKey(topic)} styles={styles} size={14} />
                  {label(topic)}
                </span>
                <strong>{topic.title}</strong>
              </button>
            )
          })}
        </div>
      </div>
    </section>
  )
}
