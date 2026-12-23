import type { Word } from './speech'

export type Caption = { start: number; end: number; words: Word[] }

export type TimelineActions = {
  seek(time: number): void
  edit(index: number, text: string): void
  moveEdge(index: number, isStart: boolean, time: number): void
}

const PEAKS_PER_SECOND = 50

export class Timeline {
  selected: number | null = null
  private scale = 100
  private duration = 0
  private peaks = new Float32Array()
  private captions: Caption[] = []
  private blocks: HTMLElement[] = []
  private readonly content = element('div', 'track')
  private readonly wave = document.createElement('canvas')
  private readonly lane = element('div', 'lane')
  private readonly words = element('div', 'lane words')
  private readonly head = element('div', 'playhead')

  constructor(private readonly root: HTMLElement, private readonly actions: TimelineActions) {
    this.content.append(this.wave, this.lane, this.words, this.head)
    root.append(this.content)
    root.addEventListener('scroll', () => this.drawWave())
    new ResizeObserver(() => this.drawWave()).observe(root)
    this.wave.addEventListener('pointerdown', (event) => {
      const seek = (event: PointerEvent) => actions.seek(this.time(event))
      seek(event)
      this.drag(this.wave, event, seek)
    })
  }

  open(duration: number, peaks: Float32Array) {
    this.duration = duration
    this.peaks = peaks as Float32Array<ArrayBuffer>
    this.selected = null
    this.zoom(Math.max(140, this.root.clientWidth / Math.max(duration, 1)))
    this.root.scrollLeft = 0
  }

  zoom(scale: number) {
    const middle = (this.root.scrollLeft + this.root.clientWidth / 2) / this.scale
    this.scale = Math.min(Math.max(scale, 10), 400)
    this.content.style.width = `${this.duration * this.scale}px`
    this.update(this.captions)
    this.root.scrollLeft = middle * this.scale - this.root.clientWidth / 2
    this.drawWave()
  }

  zoomBy(factor: number) {
    this.zoom(this.scale * factor)
  }

  update(captions: Caption[]) {
    this.captions = captions
    if (this.selected !== null && this.selected >= captions.length) this.selected = null
    this.blocks = captions.map((caption, index) => this.block(caption, index))
    this.lane.replaceChildren(...this.blocks)
    this.words.replaceChildren(...captions.flatMap((caption) => caption.words.map((word) => {
      const item = this.place(element('button', 'word'), word)
      item.textContent = word.text
      item.onclick = () => this.actions.seek(word.start + 0.001)
      return item
    })))
    this.select(this.selected)
  }

  select(index: number | null) {
    this.selected = index
    this.blocks.forEach((block, i) => block.classList.toggle('selected', i === index))
  }

  setTime(time: number, follow: boolean) {
    const x = time * this.scale
    this.head.style.transform = `translateX(${x}px)`
    const { scrollLeft, clientWidth } = this.root
    if (follow && (x < scrollLeft || x > scrollLeft + clientWidth * 0.9)) this.root.scrollLeft = x - clientWidth * 0.1
  }

  private place(item: HTMLElement, range: { start: number; end: number }) {
    item.style.left = `${range.start * this.scale}px`
    item.style.width = `${Math.max(4, (range.end - range.start) * this.scale - 2)}px`
    return item
  }

  private block(caption: Caption, index: number) {
    const text = caption.words.map((word) => word.text).join(' ')
    const block = this.place(element('div', 'caption'), caption)
    block.tabIndex = 0
    block.role = 'button'
    block.ariaLabel = text
    const label = element('span', 'label')
    label.textContent = text
    block.append(label)
    for (const isStart of [true, false]) {
      const edge = element('i', isStart ? 'edge start' : 'edge end')
      edge.addEventListener('pointerdown', (event) => {
        event.stopPropagation()
        this.select(index)
        let time: number | null = null
        this.drag(edge, event, (event) => {
          time = this.time(event)
          const range = isStart
            ? { start: Math.min(time, caption.end - 0.2), end: caption.end }
            : { start: caption.start, end: Math.max(time, caption.start + 0.2) }
          this.place(block, range)
        }, () => { if (time !== null) this.actions.moveEdge(index, isStart, time) })
      })
      block.append(edge)
    }
    block.onclick = () => {
      this.select(index)
      this.actions.seek(caption.start + 0.001)
    }
    block.ondblclick = () => this.edit(block, index, text)
    block.onkeydown = (event) => {
      if (event.key === 'Enter' && event.target === block) {
        event.preventDefault()
        this.select(index)
        this.edit(block, index, text)
      }
    }
    return block
  }

  private edit(block: HTMLElement, index: number, text: string) {
    if (block.querySelector('input')) return
    const input = document.createElement('input')
    input.value = text
    input.ariaLabel = 'Caption text'
    let finished = false
    const finish = (save: boolean) => {
      if (finished) return
      finished = true
      input.remove()
      if (save && input.value.trim() && input.value !== text) this.actions.edit(index, input.value)
    }
    input.onblur = () => finish(true)
    input.onkeydown = (event) => {
      event.stopPropagation()
      if (event.key === 'Enter' || event.key === 'Escape') finish(event.key === 'Enter')
    }
    input.onclick = input.ondblclick = (event) => event.stopPropagation()
    block.append(input)
    input.focus()
    input.select()
  }

  private time(event: PointerEvent) {
    const x = event.clientX - this.content.getBoundingClientRect().left
    return Math.min(Math.max(x / this.scale, 0), this.duration)
  }

  private drag(target: HTMLElement, start: PointerEvent, move: (event: PointerEvent) => void, end = () => {}) {
    const abort = new AbortController()
    const { signal } = abort
    target.setPointerCapture(start.pointerId)
    target.addEventListener('pointermove', move, { signal })
    const finish = () => {
      abort.abort()
      end()
    }
    target.addEventListener('pointerup', finish, { signal })
    target.addEventListener('pointercancel', finish, { signal })
  }

  /** Only the visible part is drawn, because browsers limit the size of a canvas. */
  private drawWave() {
    const { scrollLeft, clientWidth } = this.root
    const height = 44
    const ratio = devicePixelRatio
    this.wave.width = clientWidth * ratio
    this.wave.height = height * ratio
    this.wave.style.width = `${clientWidth}px`
    const context = this.wave.getContext('2d')!
    context.scale(ratio, ratio)
    context.fillStyle = getComputedStyle(this.root).getPropertyValue('--wave')
    for (let x = -(scrollLeft % 4); x < clientWidth; x += 4) {
      const from = Math.floor(((scrollLeft + x) / this.scale) * PEAKS_PER_SECOND)
      const to = Math.max(from + 1, Math.floor(((scrollLeft + x + 4) / this.scale) * PEAKS_PER_SECOND))
      let peak = 0
      for (let i = Math.max(0, from); i < to; i++) peak = Math.max(peak, this.peaks[i] ?? 0)
      const bar = Math.max(1, Math.min(1, peak * 1.3) * (height - 6))
      context.fillRect(x, (height - bar) / 2, 2.5, bar)
    }
  }
}

function element(tag: string, className: string) {
  const item = document.createElement(tag)
  item.className = className
  return item
}

export { PEAKS_PER_SECOND }
