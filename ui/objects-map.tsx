import { GraphScene, drawPreview } from './graph-scene'
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { X } from 'lucide-react'
import type { Topic, Preferences } from '../desktop/domain'
import { maxTopicLinks, type TopicGroup } from '../desktop/objects'
import { t } from '../desktop/i18n'
import { busy, call, toast } from './common'
import { saveTopic } from './topic-actions'
import {
  graphLayout,
  graphEdgeKey,
  savedGraphOptions,
  graphOptionsKey,
  type GraphNode,
} from './graph-layout'
import { useGraphCamera, type Point } from './graph-camera'
import { GraphControls } from './graph-controls'
import { observeGraphBlur } from './floating-surfaces'
import './objects-map.css'

type Drag = { start: Point; origin: Point; node?: GraphNode; moved: boolean }
export type GraphDraft = { id: string; sourceId: string }

function dropTarget(view: HTMLElement, x: number, y: number) {
  const hit = document.elementFromPoint(x, y)
  const inside = !!hit && view.contains(hit)
  const key = inside ? hit.closest<HTMLElement>('[data-node-key]')?.dataset.nodeKey : undefined
  return { key, empty: inside && !key && !hit.closest('[data-edge-key]') }
}

export function ObjectGraph({
  groups,
  createLinked,
  inspect,
  label,
  styles,
  revision,
}: {
  readonly groups: TopicGroup[]
  readonly createLinked: (draft: GraphDraft) => void
  readonly inspect: (key: string) => void
  readonly label: (topic: Topic) => string
  readonly styles: Preferences['topicStyles']
  readonly revision: number
}) {
  const [options, changeOptions] = useState(savedGraphOptions)
  useEffect(() => {
    try {
      localStorage.setItem(graphOptionsKey, JSON.stringify(options))
    } catch {
      /* Optional local appearance preference. */
    }
  }, [options])
  const positions = useRef<GraphNode[]>([])
  const drop = useRef<(Point & { id: string }) | undefined>(undefined)
  const graph = useMemo(() => {
    const layout = graphLayout(groups, options, positions.current)
    const point = drop.current
    const added = point && layout.nodes.find((node) => node.group.primary.topic.id === point.id)
    if (added && point) {
      added.x = point.x
      added.y = point.y
    }
    return { ...layout, placed: !!added }
  }, [groups, options.distance, options.repulsion])
  useLayoutEffect(() => {
    positions.current = graph.nodes
    if (graph.placed) drop.current = undefined
  }, [graph])
  const [, redraw] = useState(0)
  const { viewport, camera, setCamera, fitGraph, zoom, world } = useGraphCamera(
    graph.nodes,
    graph.placed,
  )
  const [focus, setFocus] = useState('')
  const [actionsHost, setActionsHost] = useState<HTMLElement | null>(null)
  const [connecting, connect] = useState<string>()
  const [targetKey, setTargetKey] = useState<string>()
  const [selectedEdge, selectEdge] = useState<string>()
  const preview = useRef<SVGPathElement>(null)
  const handle = useRef<HTMLButtonElement>(null)
  const [saving, setSaving] = useState(false)
  const [dragging, setDragging] = useState(false)
  const drag = useRef<Drag | undefined>(undefined)
  const suppressClick = useRef(false)
  const linkDrag = useRef<Point | undefined>(undefined)
  const [overSpace, setOverSpace] = useState(false)
  useEffect(() => {
    graph.simulation.on('tick', () => redraw((value) => value + 1))
    if (options.physics && !connecting) graph.simulation.restart()
    else graph.simulation.stop()
    return () => {
      graph.simulation.stop()
    }
  }, [graph, options.physics, connecting])
  useLayoutEffect(() => {
    setActionsHost(document.getElementById('graph-actions'))
  }, [])
  useLayoutEffect(() => {
    if (viewport.current) return observeGraphBlur(viewport.current)
  }, [actionsHost, !!graph.nodes.length])
  async function link(targetKey: string) {
    const source = groups.find((group) => group.key === connecting),
      target = groups.find((group) => group.key === targetKey)
    if (!source || !target || saving || source === target) return
    if (source.links.has(target.key)) {
      toast(t('Объекты уже связаны', 'Objects are already linked'))
      cancel()
      return
    }
    const occurrence = source.primary,
      topic = occurrence.topic
    if (busy(occurrence.entry) || (topic.related?.length ?? 0) >= maxTopicLinks) {
      toast(
        t(
          'Сейчас нельзя добавить связь к этому объекту',
          'A link cannot be added to this object right now',
        ),
      )
      return
    }
    setSaving(true)
    try {
      const result = await saveTopic(occurrence, {
        ...topic,
        origin: 'manual',
        related: [...(topic.related ?? []), target.primary.topic.id],
      })
      if (result) {
        cancel()
        toast(t('Связь добавлена', 'Link added'))
      }
    } finally {
      setSaving(false)
    }
  }
  const source = graph.nodes.find((node) => node.group.key === connecting)
  const target = graph.nodes.find((node) => node.group.key === targetKey && node !== source)
  const alreadyLinked = !!target && !!source?.group.links.has(target.group.key)
  const selected = graph.nodes.find((node) => node.group.key === focus)
  useLayoutEffect(() => {
    const button = handle.current
    return () => {
      button?.style.removeProperty('translate')
    }
  }, [connecting])
  useLayoutEffect(() => {
    if (!source || linkDrag.current) return
    drawPreview(preview.current, handle.current, source, target, target)
  }, [source, target])
  const cancel = () => {
    connect(undefined)
    setTargetKey(undefined)
    linkDrag.current = undefined
    setOverSpace(false)
  }
  async function unlink() {
    const edge = graph.edges.find(
      ({ source, target }) => graphEdgeKey(source.group.key, target.group.key) === selectedEdge,
    )
    if (!edge || saving) return
    setSaving(true)
    try {
      if (
        await call({
          op: 'unlinkRelations',
          revision,
          pairs: [
            {
              sourceId: edge.source.group.primary.topic.id,
              targetId: edge.target.group.primary.topic.id,
            },
          ],
        })
      ) {
        selectEdge(undefined)
        toast(t('Связь удалена', 'Link removed'))
      }
    } finally {
      setSaving(false)
    }
  }
  function release() {
    if (drag.current?.node && options.physics) {
      drag.current.node.fx = null
      drag.current.node.fy = null
      graph.simulation.alphaTarget(0)
    }
    if (drag.current) suppressClick.current = drag.current.moved
    drag.current = undefined
    setDragging(false)
  }
  return (
    <section className="object-graph" aria-label={t('Граф объектов', 'Object graph')}>
      {!!graph.nodes.length &&
        actionsHost &&
        createPortal(
          <GraphControls
            scale={camera.scale}
            zoom={zoom}
            fit={fitGraph}
            options={options}
            change={changeOptions}
          />,
          actionsHost,
        )}
      {connecting && (
        <div className="graph-link-status" role="status">
          {alreadyLinked
            ? t('Объекты уже связаны', 'Objects are already linked')
            : target
              ? linkDrag.current
                ? t('Отпустите, чтобы связать', 'Release to link')
                : t('Нажмите, чтобы связать', 'Activate to link')
              : overSpace
                ? t('Отпустите, чтобы создать объект', 'Release to create an object')
                : t('Выберите второй объект', 'Choose the other object')}
          <button className="icon" aria-label={t('Отмена', 'Cancel')} onClick={cancel}>
            <X size={14} />
          </button>
        </div>
      )}
      {!connecting && selectedEdge && (
        <div className="graph-link-status" role="status">
          {t('Связь выбрана · Delete, чтобы удалить', 'Link selected · Delete to remove')}
          <button
            className="icon"
            aria-label={t('Отмена', 'Cancel')}
            onClick={() => selectEdge(undefined)}
          >
            <X size={14} />
          </button>
        </div>
      )}
      <div
        ref={viewport}
        className="object-graph-viewport"
        data-grid={options.grid}
        data-dragging={dragging || undefined}
        tabIndex={0}
        aria-label={t(
          'Холст графа. Перетащите карточку или холст. Плюс создаёт связь.',
          'Graph canvas. Drag a card or the canvas. Plus creates a link.',
        )}
        onPointerDown={(event) => {
          if (event.button !== 0 && event.button !== 1) return
          const element = event.target instanceof Element ? event.target : undefined
          if (element?.closest('[data-edge-key]') || linkDrag.current) return
          selectEdge(undefined)
          const key = element?.closest<HTMLElement>('[data-node-key]')?.dataset.nodeKey
          const node = graph.nodes.find((node) => node.group.key === key)
          const owner = element?.closest('button') ?? event.currentTarget
          owner.setPointerCapture(event.pointerId)
          drag.current = {
            start: { x: event.clientX, y: event.clientY },
            origin: node ? { x: node.x, y: node.y } : camera,
            node,
            moved: false,
          }
          suppressClick.current = false
        }}
        onPointerMove={(event) => {
          if (linkDrag.current) {
            // Moving the tip must not reconcile every card and edge per pointer event.
            const tip = world({ x: event.clientX, y: event.clientY })
            const hit = dropTarget(event.currentTarget, event.clientX, event.clientY)
            const snap =
              hit.key && hit.key !== connecting
                ? graph.nodes.find((node) => node.group.key === hit.key)
                : undefined
            if (source) drawPreview(preview.current, handle.current, source, snap ?? tip, snap)
            setTargetKey(hit.key)
            setOverSpace(hit.empty)
            return
          }
          const current = drag.current
          if (!current) return
          const dx = event.clientX - current.start.x,
            dy = event.clientY - current.start.y
          if (!current.moved && Math.abs(dx) + Math.abs(dy) < 5) return
          current.moved = true
          setDragging(true)
          if (current.node) {
            current.node.x = current.node.fx = current.origin.x + dx / camera.scale
            current.node.y = current.node.fy = current.origin.y + dy / camera.scale
            if (options.physics) graph.simulation.alphaTarget(0.15).restart()
            redraw((value) => value + 1)
          } else
            setCamera((previous) => ({
              ...previous,
              x: current.origin.x + dx,
              y: current.origin.y + dy,
            }))
        }}
        onPointerUp={(event) => {
          if (linkDrag.current) {
            const { clientX: x, clientY: y } = event
            const { key, empty } = dropTarget(event.currentTarget, x, y)
            const moved = Math.hypot(x - linkDrag.current.x, y - linkDrag.current.y) >= 5
            linkDrag.current = undefined
            setOverSpace(false)
            suppressClick.current = true
            if (key && key !== connecting) void link(key)
            else if (key === connecting || !moved) {
              setTargetKey(undefined)
              if (source) drawPreview(preview.current, handle.current, source)
            } else {
              cancel()
              if (source && empty) {
                const id = crypto.randomUUID()
                drop.current = { ...world({ x, y }), id }
                createLinked({ id, sourceId: source.group.primary.topic.id })
              }
            }
          } else release()
        }}
        onPointerCancel={() => {
          release()
          cancel()
        }}
        onLostPointerCapture={() => {
          if (linkDrag.current) cancel()
          release()
        }}
        onClickCapture={(event) => {
          if (event.detail && suppressClick.current) {
            event.preventDefault()
            event.stopPropagation()
            suppressClick.current = false
          }
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape') {
            cancel()
            selectEdge(undefined)
            return
          }
          if (selectedEdge && ['Delete', 'Backspace'].includes(event.key)) {
            event.preventDefault()
            void unlink()
            return
          }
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
          } else if (event.key === '+' || event.key === '=') zoom(camera.scale * 1.25)
          else if (event.key === '-') zoom(camera.scale / 1.25)
          else if (event.key === '0') fitGraph()
        }}
      >
        <GraphScene
          graph={graph}
          camera={camera}
          selected={selected}
          source={source}
          preview={preview}
          handle={handle}
          target={target}
          alreadyLinked={alreadyLinked}
          selectedEdge={selectedEdge}
          selectEdge={(key) => {
            cancel()
            selectEdge(key)
            viewport.current?.focus({ preventScroll: true })
          }}
          connecting={connecting}
          saving={saving}
          labels={options.labels}
          styles={styles}
          label={label}
          focusNode={(key) => {
            setFocus(key)
            if (connecting && !linkDrag.current) setTargetKey(key)
          }}
          activate={(key) => (connecting ? void link(key) : inspect(key))}
          beginLink={(key, event) => {
            connect(key)
            selectEdge(undefined)
            setTargetKey(undefined)
            preview.current?.removeAttribute('d')
            if (event) {
              linkDrag.current = { x: event.clientX, y: event.clientY }
              viewport.current?.focus({ preventScroll: true })
              viewport.current?.setPointerCapture(event.pointerId)
            }
          }}
        />
      </div>
    </section>
  )
}
