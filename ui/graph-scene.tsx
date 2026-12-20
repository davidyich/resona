import { Plus } from 'lucide-react'
import { useId, type PointerEvent, type RefObject } from 'react'
import type { Topic, Preferences } from '../desktop/domain'
import { t } from '../desktop/i18n'
import { topicTypeKey } from '../desktop/objects'
import { busy } from './common'
import { TopicSymbol } from './topic-symbol'
import type { GraphNode, GraphEdge } from './graph-layout'
import { graphEdgeKey } from './graph-layout'

type Point = { x: number; y: number }

// Use the card edge facing the pointer. A single shallow arc has no
// inflection or backwards tangent, even directly above or left of the card.
function boundary(card: Point, toward: Point) {
  const x = toward.x - card.x
  const y = toward.y - card.y
  const scale = 1 / Math.max(1, Math.abs(x) / 78, Math.abs(y) / 36)
  return { x: card.x + x * scale, y: card.y + y * scale }
}

export function drawPreview(
  path: SVGPathElement | null,
  handle: HTMLButtonElement | null,
  source: Point,
  tip?: Point,
  target?: Point,
) {
  if (!tip || (Math.abs(tip.x - source.x) < 78 && Math.abs(tip.y - source.y) < 36)) {
    path?.removeAttribute('d')
    handle?.style.removeProperty('translate')
    return
  }
  const from = boundary(source, tip)
  const to = target ? boundary(target, from) : tip
  const dx = to.x - from.x
  const dy = to.y - from.y
  const bend = Math.min(0.14, 24 / Math.max(1, Math.hypot(dx, dy)))
  const cx = from.x + dx / 2 - dy * bend
  const cy = from.y + dy / 2 + dx * bend
  if (handle) handle.style.translate = `${from.x - source.x - 78}px ${from.y - source.y}px`
  path?.setAttribute('d', `M ${from.x} ${from.y} Q ${cx} ${cy} ${to.x} ${to.y}`)
}

export function GraphScene({
  graph,
  camera,
  selected,
  source,
  preview,
  handle,
  target,
  alreadyLinked,
  selectedEdge,
  selectEdge,
  connecting,
  saving,
  labels,
  styles,
  label,
  focusNode,
  activate,
  beginLink,
}: {
  readonly graph: { nodes: GraphNode[]; edges: GraphEdge[] }
  readonly camera: Point & { scale: number }
  readonly selected?: GraphNode
  readonly source?: GraphNode
  readonly handle: RefObject<HTMLButtonElement | null>
  readonly preview: RefObject<SVGPathElement | null>
  readonly target?: GraphNode
  readonly alreadyLinked: boolean
  readonly selectedEdge?: string
  readonly selectEdge: (key: string) => void
  readonly connecting?: string
  readonly saving: boolean
  readonly labels: boolean
  readonly styles: Preferences['topicStyles']
  readonly label: (topic: Topic) => string
  readonly focusNode: (key: string) => void
  readonly activate: (key: string) => void
  readonly beginLink: (key: string, event?: PointerEvent) => void
}) {
  const mask = useId()
  const transform = `translate(${camera.x}px, ${camera.y}px) scale(${camera.scale})`
  return (
    <>
      {/* Keep the native tint beneath cards, without leaking the grid or
          connection strokes through their translucent fill. */}
      <div className="graph-underlay" style={{ mask: `url(#${mask})` }}>
        <svg width="100%" height="100%" aria-hidden="true">
          <defs>
            <mask id={mask} maskUnits="userSpaceOnUse" x="0" y="0" width="100%" height="100%">
              <rect width="100%" height="100%" fill="white" />
              <g style={{ transform }}>
                {graph.nodes.map(({ group, x, y }) => (
                  <rect
                    key={group.key}
                    x={x - 78}
                    y={y - 36}
                    width="156"
                    height="72"
                    rx="12"
                    fill="black"
                  />
                ))}
              </g>
            </mask>
          </defs>
        </svg>
        <div className="object-graph-world" style={{ transform }}>
          <svg className="object-graph-edges" aria-label={t('Связи объектов', 'Object relations')}>
            {graph.edges.map(({ source: a, target: b }) => {
              const key = graphEdgeKey(a.group.key, b.group.key)
              return (
                <g key={key} data-edge-key={key} data-selected={selectedEdge === key}>
                  <line
                    x1={a.x}
                    y1={a.y}
                    x2={b.x}
                    y2={b.y}
                    data-highlight={selected === a || selected === b}
                    vectorEffect="non-scaling-stroke"
                  />
                  <path
                    className="graph-edge-hit"
                    d={`M ${a.x} ${a.y} L ${b.x} ${b.y}`}
                    vectorEffect="non-scaling-stroke"
                    role="button"
                    tabIndex={0}
                    aria-label={a.group.primary.topic.title + ' ↔ ' + b.group.primary.topic.title}
                    aria-pressed={selectedEdge === key}
                    onClick={(event) => {
                      event.stopPropagation()
                      selectEdge(key)
                    }}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter' || event.key === ' ') {
                        event.preventDefault()
                        event.stopPropagation()
                        selectEdge(key)
                      }
                    }}
                  />
                </g>
              )
            })}
          </svg>
          {source && (
            <svg className="graph-preview-layer" aria-hidden="true">
              <defs>
                <marker
                  id="graph-link-tip"
                  markerUnits="userSpaceOnUse"
                  markerWidth="10"
                  markerHeight="10"
                  refX="5"
                  refY="5"
                >
                  <circle cx="5" cy="5" r="4" fill="var(--accent-ink)" />
                </marker>
              </defs>
              <path
                markerEnd="url(#graph-link-tip)"
                ref={preview}
                className="graph-link-preview"
                data-linked={alreadyLinked}
                vectorEffect="non-scaling-stroke"
              />
            </svg>
          )}
        </div>
      </div>
      <div className="object-graph-world" style={{ transform }}>
        {graph.nodes.map((node) => {
          const { group, x, y } = node,
            { topic } = group.primary
          return (
            <div
              key={group.key}
              className="object-graph-card"
              data-node-key={group.key}
              data-connecting={connecting === group.key}
              data-link-target={target === node ? (alreadyLinked ? 'linked' : 'new') : undefined}
              style={{ left: x - 78, top: y - 36 }}
              onPointerEnter={() => focusNode(group.key)}
              onPointerLeave={() => focusNode('')}
            >
              <button
                type="button"
                className="object-graph-node"
                data-linked={!!selected && selected.group.links.has(group.key)}
                aria-label={topic.title + ' · ' + label(topic)}
                onFocus={() => focusNode(group.key)}
                onBlur={() => focusNode('')}
                onClick={() => activate(group.key)}
              >
                {labels && (
                  <span>
                    <TopicSymbol typeKey={topicTypeKey(topic)} styles={styles} size={14} />
                    {label(topic)}
                  </span>
                )}
                <strong>{topic.title}</strong>
              </button>
              <button
                type="button"
                className="graph-link-handle"
                ref={source === node ? handle : undefined}
                disabled={saving || busy(group.primary.entry)}
                aria-label={t('Связать: ', 'Link: ') + topic.title}
                aria-pressed={connecting === group.key}
                onPointerDown={(event) => {
                  event.stopPropagation()
                  if (event.button !== 0) return
                  beginLink(group.key, event)
                }}
                onClick={(event) => {
                  event.stopPropagation()
                  beginLink(group.key)
                }}
              >
                <Plus size={14} />
              </button>
            </div>
          )
        })}
      </div>
    </>
  )
}
