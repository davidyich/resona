// One transient tooltip per window. It does not participate in layout or track the mouse every frame.
export function setupHints() {
  const tip = document.createElement('div')
  tip.className = 'hint-bubble'
  tip.popover = 'manual'
  tip.setAttribute('role', 'tooltip')
  document.body.append(tip)
  let timer: number | undefined
  let target: HTMLElement | null = null
  function clear() {
    clearTimeout(timer)
    target = null
    if (tip.matches(':popover-open')) tip.hidePopover()
  }
  function show(event: Event) {
    const el = (event.target as Element).closest<HTMLElement>('[data-hint]')
    if (el === target) return
    clear()
    if (!el || !el.dataset.hint) return
    target = el
    timer = window.setTimeout(() => {
      if (!el.isConnected || (!el.matches(':hover') && !el.contains(document.activeElement))) return
      const r = el.getBoundingClientRect()
      const host =
        el.closest('dialog:modal > .modal, .audio-sources-content') ??
        document.getElementById('root') ??
        document.body
      host.append(tip)
      tip.textContent = el.dataset.hint!
      tip.showPopover()
      const top = r.top - 6 - tip.offsetHeight
      tip.style.top =
        Math.max(4, top > 4 ? top : Math.min(innerHeight - tip.offsetHeight - 4, r.bottom + 6)) + 'px'
      tip.style.left =
        Math.max(6, Math.min(innerWidth - tip.offsetWidth - 6, r.x + (r.width - tip.offsetWidth) / 2)) +
        'px'
    }, 520)
  }
  document.addEventListener('pointerover', show)
  document.addEventListener('focusin', show)
  document.addEventListener('focusout', clear)
  document.addEventListener(
    'keydown',
    (event) => {
      // Holding a shortcut modifier shouldn't dismiss or reset a hover hint.
      if (['Control', 'Alt', 'AltGraph', 'Shift', 'Meta'].includes(event.key)) return
      if (event.key === 'Escape' && tip.matches(':popover-open')) {
        event.preventDefault()
        event.stopPropagation()
      }
      clear()
    },
    true,
  )
  for (const event of ['pointerdown', 'blur', 'resize', 'scroll'])
    window.addEventListener(event, clear, true)
  document.documentElement.addEventListener('pointerleave', clear)
}
