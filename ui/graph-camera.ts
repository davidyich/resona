import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { graphBounds, type GraphNode } from './graph-layout'

export type Point = { x: number; y: number }

// The camera owns viewport coordinates; graph gestures work in world coordinates.
export function useGraphCamera(nodes: GraphNode[], placedAtPointer: boolean) {
  const viewport = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })
  const [camera, setCamera] = useState({ x: 0, y: 0, scale: 1 })
  const cameraRef = useRef(camera)
  cameraRef.current = camera
  useLayoutEffect(() => {
    const view = viewport.current
    if (!view) return
    const observer = new ResizeObserver(([entry]) => setSize(entry.contentRect))
    observer.observe(view)
    return () => observer.disconnect()
  }, [])
  function fitGraph() {
    const area = graphBounds(nodes)
    const scale = Math.max(
      0.02,
      Math.min(1, (size.width - 40) / area.width, (size.height - 180) / area.height),
    )
    setCamera({
      x: (size.width - area.width * scale) / 2 - area.x * scale,
      y: (size.height - area.height * scale) / 2 - area.y * scale,
      scale,
    })
  }
  const previousCount = useRef(nodes.length)
  useLayoutEffect(() => {
    const placed = placedAtPointer && nodes.length > previousCount.current
    previousCount.current = nodes.length
    if (size.width && size.height && !placed) fitGraph()
  }, [size.width, size.height, nodes.length])
  function zoom(next: number, anchor = { x: size.width / 2, y: size.height / 2 }) {
    setCamera((previous) => {
      const scale = Math.max(0.02, Math.min(3, next)),
        ratio = scale / previous.scale
      return {
        x: anchor.x - (anchor.x - previous.x) * ratio,
        y: anchor.y - (anchor.y - previous.y) * ratio,
        scale,
      }
    })
  }
  useEffect(() => {
    const view = viewport.current
    if (!view) return
    function wheel(event: WheelEvent) {
      event.preventDefault()
      if (!view) return
      const rect = view.getBoundingClientRect()
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? rect.height : 1
      zoom(
        cameraRef.current.scale *
          Math.exp(-(event.deltaY || event.deltaX) * unit * (event.ctrlKey ? 0.008 : 0.002)),
        {
          x: event.clientX - rect.left,
          y: event.clientY - rect.top,
        },
      )
    }
    view.addEventListener('wheel', wheel, { passive: false })
    return () => view.removeEventListener('wheel', wheel)
  }, [])
  function world(client: Point): Point {
    const rect = viewport.current?.getBoundingClientRect()
    return {
      x: (client.x - (rect?.left ?? 0) - camera.x) / camera.scale,
      y: (client.y - (rect?.top ?? 0) - camera.y) / camera.scale,
    }
  }
  return { viewport, camera, setCamera, fitGraph, zoom, world }
}
