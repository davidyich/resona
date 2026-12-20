import { forceSimulation, forceLink, forceManyBody, forceCollide, forceX, forceY } from 'd3-force'
import type { SimulationNodeDatum } from 'd3-force'
import type { TopicGroup } from '../desktop/objects'

export type GraphOptions = {
  readonly physics: boolean
  readonly distance: number
  readonly repulsion: number
  readonly labels: boolean
  readonly grid: boolean
}
export const initialGraphOptions: GraphOptions = {
  physics: true,
  distance: 230,
  repulsion: 650,
  labels: true,
  grid: true,
}
export const graphOptionsKey = 'resona.graph-options.v1'
export function savedGraphOptions(): GraphOptions {
  try {
    const saved = JSON.parse(localStorage.getItem(graphOptionsKey) ?? '{}')
    return {
      physics: typeof saved.physics === 'boolean' ? saved.physics : initialGraphOptions.physics,
      labels: typeof saved.labels === 'boolean' ? saved.labels : initialGraphOptions.labels,
      grid: typeof saved.grid === 'boolean' ? saved.grid : initialGraphOptions.grid,
      distance: [190, 230, 330].includes(saved.distance)
        ? saved.distance
        : initialGraphOptions.distance,
      repulsion: [200, 650, 1800].includes(saved.repulsion)
        ? saved.repulsion
        : initialGraphOptions.repulsion,
    }
  } catch {
    return initialGraphOptions
  }
}
// Position and velocity belong to d3's mutable simulation; library objects never do.
export interface GraphNode extends SimulationNodeDatum {
  readonly group: TopicGroup
  x: number
  y: number
}
export type GraphEdge = { readonly source: GraphNode; readonly target: GraphNode }

export const graphEdgeKey = (a: string, b: string) => JSON.stringify([a, b].sort())

export function graphLayout(groups: TopicGroup[], options: GraphOptions, previous: GraphNode[] = []) {
  const positions = new Map(previous.map((node) => [node.group.key, node]))
  const nodes: GraphNode[] = groups.map((group, i) => {
    const angle = i * Math.PI * (3 - Math.sqrt(5))
    const radius = 110 * Math.sqrt(i)
    const saved = positions.get(group.key)
    return { group, x: saved?.x ?? Math.cos(angle) * radius, y: saved?.y ?? Math.sin(angle) * radius }
  })
  const byKey = new Map(nodes.map((node) => [node.group.key, node]))
  const edges: GraphEdge[] = []
  for (const source of nodes)
    for (const key of source.group.links) {
      const target = byKey.get(key)
      if (target && key > source.group.key) edges.push({ source, target })
    }
  const simulation = forceSimulation(nodes)
    .stop()
    .force('links', forceLink<GraphNode, GraphEdge>(edges).distance(options.distance).strength(0.25))
    .force('charge', forceManyBody<GraphNode>().strength(-options.repulsion))
    .force('collision', forceCollide<GraphNode>(94).iterations(2))
    .force('x', forceX<GraphNode>(0).strength(0.025))
    .force('y', forceY<GraphNode>(0).strength(0.025))
    .velocityDecay(0.35)
  if (previous.length) simulation.alpha(0.18)
  else simulation.tick(Math.min(180, Math.max(50, Math.round(12000 / Math.max(1, nodes.length)))))
  return { nodes, edges, simulation }
}

export function graphBounds(nodes: GraphNode[]) {
  const xs = nodes.map((node) => node.x),
    ys = nodes.map((node) => node.y)
  const x = Math.min(0, ...xs) - 100,
    y = Math.min(0, ...ys) - 60
  return { x, y, width: Math.max(0, ...xs) + 100 - x, height: Math.max(0, ...ys) + 60 - y }
}
