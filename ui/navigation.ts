import { useEffect } from 'react'

type Direction = 'back' | 'forward'

function direction(event: KeyboardEvent): Direction | undefined {
  if (event.defaultPrevented || event.isComposing || event.shiftKey || event.ctrlKey) return
  if (event.key === 'BrowserBack') return 'back'
  if (event.key === 'BrowserForward') return 'forward'
  // Physical keys keep Command+[ and Command+] usable on Cyrillic keyboards.
  if (event.metaKey && !event.altKey) {
    if (event.code === 'BracketLeft' || event.key === '[') return 'back'
    if (event.code === 'BracketRight' || event.key === ']') return 'forward'
  }
  if (event.altKey && !event.metaKey) {
    if (event.key === 'ArrowLeft') return 'back'
    if (event.key === 'ArrowRight') return 'forward'
  }
}

export function useBrowserNavigation(navigate: (direction: Direction) => void, editor = false) {
  useEffect(() => {
    function handle(event: KeyboardEvent | MouseEvent) {
      if (event.defaultPrevented || document.querySelector('.key-entry[aria-pressed=true]')) return
      const dialog = Array.from(document.querySelectorAll('dialog[open]')).at(-1)
      if (editor ? !dialog?.querySelector('.object-editor') : !!dialog) return
      const step =
        event instanceof KeyboardEvent
          ? direction(event)
          : event.button === 3
            ? 'back'
            : event.button === 4
              ? 'forward'
              : undefined
      if (!step) return
      event.preventDefault()
      if (event.type !== 'mousedown' && !(event instanceof KeyboardEvent && event.repeat))
        navigate(step)
    }
    window.addEventListener('keydown', handle)
    window.addEventListener('mousedown', handle)
    window.addEventListener('mouseup', handle)
    return () => {
      window.removeEventListener('keydown', handle)
      window.removeEventListener('mousedown', handle)
      window.removeEventListener('mouseup', handle)
    }
  }, [editor, navigate])
}
