import { bounds, sourceBlur } from './floating-surfaces'

// Blur only library content. A backdrop filter also samples the native window
// material and darkens transparent windows before the status bar.
export function observeDockBlur(bar: HTMLElement) {
  const viewport = bar.closest('main')?.querySelector<HTMLElement>(':scope > .scroll')
  if (!viewport) return
  const { filter, boxes } = sourceBlur('dock-blur', 14)
  filter.querySelector('[result="blur"]')?.setAttribute('stdDeviation', '4')
  filter.querySelector('[result="mask"]')?.setAttribute('stdDeviation', '1')
  const place = () => {
    const area = viewport.getBoundingClientRect()
    const top = bar.getBoundingClientRect().top - area.top + 6
    boxes.forEach((box, index) => {
      box.setAttribute('flood-opacity', String((index + 1) / boxes.length))
      const y = top + index * 4
      bounds(box, 0, y, area.width, index === boxes.length - 1 ? area.height - y : 4)
    })
  }
  const observer = new ResizeObserver(place)
  observer.observe(viewport)
  observer.observe(bar)
  place()
  viewport.setAttribute('data-dock-blur', '')
  return () => {
    observer.disconnect()
    viewport.removeAttribute('data-dock-blur')
    filter.remove()
  }
}
