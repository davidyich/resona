import { ipcRenderer } from 'electron'

// A full-window effect paints the empty margin too. Give each visible island
// its own clipped native material, including popovers in Chromium's top layer.
export function observeMaterialSurfaces(selectors: string) {
  if (!['darwin', 'win32'].includes(process.platform)) return
  window.addEventListener('DOMContentLoaded', () => {
    const root = document.documentElement
    const reduce = matchMedia('(prefers-reduced-transparency: reduce)')
    let last = ''
    let lastElements: HTMLElement[] = []
    let frame = 0
    let revision = 0
    let marked: HTMLElement[] = []
    const update = () => {
      frame = 0
      const elements = [...document.querySelectorAll<HTMLElement>(selectors)].slice(0, 16)
      const rects = Array.from({ length: 16 }, (_, slot) => {
        const el = elements[slot]
        if (!el || reduce.matches || root.dataset.glass !== 'true') return [0, 0, 0, 0, 0]
        const rect = el.getBoundingClientRect()
        const radius = Math.min(
          parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0,
          rect.height / 2,
        )
        return [rect.x, rect.y, rect.width, rect.height, radius]
      })
      const key = JSON.stringify(rects)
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
        .invoke('compact-material', rects)
        .then((enabled: boolean) => {
          if (current !== revision) return
          marked.forEach((el) => el.removeAttribute('data-material'))
          marked = enabled ? elements : []
          marked.forEach((el) => el.setAttribute('data-material', ''))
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
