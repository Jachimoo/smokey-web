import { t } from './i18n'

export const find = <T extends Element = HTMLElement>(id: string) => document.getElementById(id) as unknown as T

export function element<K extends keyof HTMLElementTagNameMap>(
  tag: K, props: Partial<Omit<HTMLElementTagNameMap[K], 'style'>> = {}, ...children: (Node | string)[]
) {
  const item = document.createElement(tag)
  Object.assign(item, props as object)
  item.append(...children)
  return item
}

/** Resolves to the number of the pressed button, or to the last one when the dialog is dismissed. */
export function ask(title: string, text: string, buttons: string[]) {
  return new Promise<number>((resolve) => {
    let answer = buttons.length - 1
    const dialog = element('dialog', { className: 'ask' }, element('h2', { textContent: title }), element('p', { textContent: text }))
    dialog.append(element('div', { className: 'buttons' }, ...buttons.map((label, index) => element('button', {
      textContent: label,
      className: index === 0 ? 'primary' : '',
      onclick: () => {
        answer = index
        dialog.close()
      },
    }))))
    dialog.onclose = () => {
      dialog.remove()
      resolve(answer)
    }
    document.body.append(dialog)
    dialog.showModal()
  })
}

export type MenuItem = { label: string; run: () => void; disabled?: boolean } | null

let closeMenu = () => {}

/** `null` is a separator. */
export function showMenu(items: MenuItem[], x: number, y: number) {
  closeMenu()
  const abort = new AbortController()
  const { signal } = abort
  const before = document.activeElement as HTMLElement | null
  const buttons = items.map((item) => item === null ? element('hr') : element('button', {
    textContent: item.label, role: 'menuitem', disabled: item.disabled ?? false,
    onclick: () => {
      closeMenu()
      item.run()
    },
  }))
  const menu = element('div', { className: 'menu', role: 'menu' }, ...buttons)
  closeMenu = () => {
    abort.abort()
    menu.remove()
    closeMenu = () => {}
  }
  document.body.append(menu)
  menu.style.left = `${Math.max(4, Math.min(x, innerWidth - menu.offsetWidth - 4))}px`
  menu.style.top = `${Math.max(4, Math.min(y, innerHeight - menu.offsetHeight - 4))}px`
  const enabled = [...menu.querySelectorAll<HTMLButtonElement>('button:enabled')]
  enabled[0]?.focus({ preventScroll: true })
  addEventListener('pointerdown', (event) => { if (!menu.contains(event.target as Node)) closeMenu() }, { signal, capture: true })
  addEventListener('blur', () => closeMenu(), { signal })
  addEventListener('resize', () => closeMenu(), { signal })
  menu.addEventListener('contextmenu', (event) => event.preventDefault())
  menu.addEventListener('keydown', (event) => {
    event.stopPropagation()
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    if (step) {
      event.preventDefault()
      const at = enabled.indexOf(document.activeElement as HTMLButtonElement)
      enabled[(at + step + enabled.length) % enabled.length]?.focus()
    } else if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault()
      closeMenu()
      before?.focus()
    }
  })
}

/** Follows the pointer from `start` until it is released, even outside the element. */
export function drag(target: Element, start: PointerEvent, move: (event: PointerEvent) => void, end: (event: PointerEvent) => void) {
  const abort = new AbortController()
  const options = { signal: abort.signal }
  target.setPointerCapture(start.pointerId)
  target.addEventListener('pointermove', (event) => move(event as PointerEvent), options)
  for (const type of ['pointerup', 'pointercancel']) {
    target.addEventListener(type, (event) => {
      abort.abort()
      end(event as PointerEvent)
    }, options)
  }
}

export const failure = (error: unknown) => (error instanceof Error ? error.message : String(error)) || t('unknown error')
