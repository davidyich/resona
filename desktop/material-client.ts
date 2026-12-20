import { ipcRenderer } from 'electron'

// A full-window effect paints the empty margin too. Give each visible island
// its own clipped native material, including popovers in Chromium's top layer.
export function observeMaterialSurfaces(selectors: string) {
  if (process.platform !== 'darwin' && process.platform !== 'win32') return
  window.addEventListener('DOMContentLoaded', () => {
    const root = document.documentElement
    root.dataset.platform = process.platform
    const reduce = matchMedia('(prefers-reduced-transparency: reduce)')
    let last = ''
    let lastElements: HTMLElement[] = []
    let frame = 0
    let revision = 0
    let marked: HTMLElement[] = []
    const update = () => {
      frame = 0
      const elements = [...document.querySelectorAll<HTMLElement>(selectors)].slice(0, 16)
      const glass = !reduce.matches && root.dataset.glass === 'true'
      const rects = Array.from({ length: 16 }, (_, slot) => {
        const el = elements[slot]
        if (!el || (process.platform !== 'win32' && !glass)) return [0, 0, 0, 0, 0, 0]
        const menu = el.matches('.audio-sources, .rs-popover')
        // Transforms do not notify ResizeObserver. Follow the moving surface
        // only for the lifetime of the menu's enter/exit transition.
        if (
          menu &&
          el.getAnimations().some((a) => a instanceof CSSTransition && a.playState === 'running')
        )
          schedule()
        const style = getComputedStyle(el)
        const rect = el.getBoundingClientRect()
        const radius = Math.min(parseFloat(style.borderTopLeftRadius) || 0, rect.height / 2)
        return [rect.x, rect.y, rect.width, rect.height, radius, menu ? Number(style.opacity) : 1]
      })
      const key = JSON.stringify([glass, devicePixelRatio, rects])
      if (
        last === key &&
        elements.length === lastElements.length &&
        elements.every((el, i) => el === lastElements[i])
      )
        return
      last = key
      lastElements = elements
      const current = ++revision
      void ipcRenderer
        .invoke(
          'compact-material',
          rects,
          glass,
          elements.findIndex((el) => el.matches('.recorder.floating, #pill, #progress')),
        )
        .then((enabled: boolean) => {
          if (current !== revision) return
          const next = enabled ? elements : []
          for (const el of marked) if (!next.includes(el)) el.removeAttribute('data-material')
          for (const el of next) if (!marked.includes(el)) el.setAttribute('data-material', '')
          marked = next
        })
        .catch(() => {
          if (current !== revision) return
          marked.forEach((el) => el.removeAttribute('data-material'))
          marked = []
        })
    }
    const schedule = () => {
      if (!frame) frame = requestAnimationFrame(update)
    }
    const resize = new ResizeObserver(schedule)
    const observe = () => {
      resize.disconnect()
      document.querySelectorAll(selectors).forEach((el) => resize.observe(el))
      schedule()
    }
    new MutationObserver(observe).observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ['hidden', 'open'],
    })
    new MutationObserver(schedule).observe(root, { attributeFilter: ['class', 'data-glass'] })
    document.addEventListener('toggle', observe, true)
    window.addEventListener('resize', schedule)
    reduce.addEventListener('change', schedule)
    observe()
  })
}
