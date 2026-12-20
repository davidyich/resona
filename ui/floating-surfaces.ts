// A translucent Electron window composites the backdrop sample over the original
// sharp pixels. Blur the source under each menu too, preserving desktop vibrancy.
export function sourceBlur(id: string, count: number) {
  const template = document.getElementById('menu-blur')!
  const filter = template.cloneNode(true) as SVGFilterElement
  filter.id = id
  const merge = filter.querySelector('feMerge')!
  const boxes = Array.from({ length: count }, (_, index) => {
    const box = document.createElementNS('http://www.w3.org/2000/svg', 'feFlood')
    const input = document.createElementNS('http://www.w3.org/2000/svg', 'feMergeNode')
    box.setAttribute('result', 'box' + index)
    input.setAttribute('in', 'box' + index)
    merge.before(box)
    merge.append(input)
    return box
  })
  template.after(filter)
  return { filter, boxes }
}

export function bounds(node: SVGElement, x: number, y: number, width: number, height: number) {
  node.setAttribute('x', String(x))
  node.setAttribute('y', String(y))
  node.setAttribute('width', String(Math.max(0, width)))
  node.setAttribute('height', String(Math.max(0, height)))
}

export function observeMenuBlur() {
  const menus = '[popover]:popover-open'
  const layers =
    ':root:not(.mini) #root:not(:has(dialog:modal)), :root.mini #root:has(.recording-workspace), dialog:modal > .modal, .audio-sources-content'
  const active = new Map<HTMLElement, SVGFilterElement>()
  const regions: { host: HTMLElement; panel: HTMLElement; box: SVGFEFloodElement }[] = []

  function place() {
    for (const { host, panel, box } of regions) {
      if (!panel.isConnected) return update()
      const base = host.getBoundingClientRect()
      // Fixed popovers use viewport coordinates. Ignore their entrance translation.
      bounds(
        box,
        panel.offsetLeft - base.left + 1,
        panel.offsetTop - base.top + 1,
        panel.offsetWidth - 2,
        panel.offsetHeight - 2,
      )
    }
  }

  const size = new ResizeObserver(place)
  const position = new MutationObserver(place)
  function update() {
    size.disconnect()
    position.disconnect()
    for (const [host, filter] of active) {
      host.removeAttribute('data-menu-blur')
      host.style.removeProperty('--menu-blur')
      filter.remove()
    }
    active.clear()
    regions.length = 0

    // A submenu can extend past its parent. Merge every covered rectangle on
    // each underlying layer, without blurring the gaps or the menu itself.
    for (const host of document.querySelectorAll<HTMLElement>(layers)) {
      const panels = host.querySelectorAll<HTMLElement>(menus)
      if (!panels.length) continue
      const { filter, boxes } = sourceBlur('menu-blur-' + active.size, panels.length)
      panels.forEach((panel, index) => {
        regions.push({ host, panel, box: boxes[index] })
        size.observe(panel)
        position.observe(panel, { attributes: true, attributeFilter: ['style'] })
      })
      host.style.setProperty('--menu-blur', 'url(#' + filter.id + ')')
      host.setAttribute('data-menu-blur', '')
      active.set(host, filter)
    }
    place()
  }
  document.addEventListener(
    'toggle',
    (event) => {
      if (event.target instanceof HTMLElement) update()
    },
    true,
  )
}

// Search overlays the scroll viewport, not the native desktop. Keep the
// source blur behind the field and the currently visible results only.
export function observeSearchBlur(bar: HTMLElement, popup: HTMLElement | null) {
  const viewport = bar.closest('main')?.querySelector<HTMLElement>(':scope > .scroll')
  if (!viewport) return
  return observeSurfaceBlur(viewport, popup ? [bar, popup] : [bar], 'search-blur')
}

// The graph extends past its scroll wrapper and sits under both toolbars.
// Sample cards and grid together, keeping the controls outside the filtered layer.
export function observeGraphBlur(viewport: HTMLElement) {
  const page = viewport.closest('.rd-objects-page')!
  const main = page.closest('main')!
  const dock = main.querySelector('.workspace-dock')
  const root = document.getElementById('root')!
  const toolbar = page.querySelector('.rd-object-toolbar')!
  const graph = viewport.parentElement!
  const targets = () => [
    ...toolbar.querySelectorAll<HTMLElement>(
      '.rd-views button, .type-settings, .rs-trigger, .rd-create-object',
    ),
    ...graph.querySelectorAll<HTMLElement>('.graph-link-status'),
    ...root.querySelectorAll<HTMLElement>(':scope > .toast'),
    ...(dock?.querySelectorAll<HTMLElement>(
      '.object-graph-tools, .library-bar, .library-results[data-open=true], .assistant-mentions',
    ) ?? []),
  ]
  let stop: (() => void) | undefined
  let current: HTMLElement[] = []
  function update() {
    const next = targets()
    if (current.length === next.length && current.every((el, i) => el === next[i])) return
    stop?.()
    current = next
    stop = next.length ? observeSurfaceBlur(viewport, next, 'graph-blur') : undefined
  }
  // Watch panel changes, never the moving cards inside the canvas.
  const changes = new MutationObserver(update)
  for (const host of [root, graph, toolbar]) changes.observe(host, { childList: true })
  if (dock) changes.observe(dock, { childList: true, subtree: true, attributeFilter: ['data-open'] })
  update()
  return () => {
    changes.disconnect()
    stop?.()
  }
}

// Chromium can drop a local feImage mask when an animated descendant moves
// to a compositor layer. Keep the mask in filter primitives and sample the
// corner arc symmetrically around the rendered edge.
function observeSurfaceBlur(
  viewport: HTMLElement,
  surfaces: HTMLElement[],
  id: 'search-blur' | 'graph-blur',
) {
  const steps = surfaces.map((el) => (el.closest('.rd-object-toolbar') ? 8 : 16))
  const { filter, boxes } = sourceBlur(
    id,
    steps.reduce((n, count) => n + count, 0),
  )
  filter.querySelector('[result="mask"]')!.setAttribute('stdDeviation', '0.55')
  const blur = filter.querySelector<SVGElement>('[result="blur"]')!
  const place = () => {
    const base = viewport.getBoundingClientRect()
    const rects = surfaces.map((el) => el.getBoundingClientRect())
    let index = 0
    rects.forEach(({ left, top, width, height }, i) => {
      const element = surfaces[i]
      const style = getComputedStyle(
        element.matches('.library-bar') && !element.querySelector('.assistant-reference-tokens')
          ? (element.querySelector('.library-input') ?? element)
          : element,
      )
      const radius = Math.min(parseFloat(style.borderTopLeftRadius), width / 2, height / 2)
      const y =
        element.matches('.library-results, .assistant-mentions') && element.parentElement
          ? element.parentElement.getBoundingClientRect().top + element.offsetTop
          : top
      const step = Math.PI / (2 * steps[i])
      for (let n = 0; n < steps[i]; n++) {
        const dx = radius * (1 - Math.cos(step * (n + 0.25)))
        const dy = radius * (1 - Math.sin(step * (n + 0.75)))
        bounds(
          boxes[index++],
          left - base.left + dx,
          y - base.top + dy,
          width - 2 * dx,
          height - 2 * dy,
        )
      }
    })
    const left = Math.min(...rects.map((r) => r.left))
    const top = Math.min(...rects.map((r) => r.top))
    const right = Math.max(...rects.map((r) => r.right))
    const bottom = Math.max(...rects.map((r) => r.bottom))
    bounds(blur, left - base.left - 48, top - base.top - 48, right - left + 96, bottom - top + 96)
  }
  const resize = new ResizeObserver(place)
  resize.observe(viewport)
  for (const host of viewport
    .closest('main')
    ?.querySelectorAll('#graph-actions, #suggestions-actions') ?? [])
    resize.observe(host)
  for (const el of surfaces) {
    resize.observe(el, { box: 'border-box' })
    if (el.parentElement) resize.observe(el.parentElement)
    el.addEventListener('animationend', place)
  }
  place()
  viewport.setAttribute('data-' + id, '')
  return () => {
    resize.disconnect()
    for (const el of surfaces) el.removeEventListener('animationend', place)
    viewport.removeAttribute('data-' + id)
    filter.remove()
  }
}
