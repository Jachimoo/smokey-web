import { CanvasSink, type InputVideoTrack } from 'mediabunny'
import { drag, element, showMenu, type MenuItem } from './dom'
import type { Editor } from './editor'
import { clock, t } from './i18n'

export const PEAKS_PER_SECOND = 50

const RULER = 20
const FILM = 44
const WAVE = 34
const PICTURES = RULER + FILM + WAVE
const CAPTIONS = { top: PICTURES + 6, height: 36 }
const WORDS = { top: CAPTIONS.top + CAPTIONS.height + 4, height: 28 }

type Target =
  | { part: 'background' }
  | { part: 'body' | 'start' | 'end'; caption: number }
  | { part: 'word' | 'wordStart'; caption: number; word: number }

type Editing = { caption: number; word: number | null; group: number; original: string; input: HTMLInputElement }

export class Timeline {
  static readonly range = [4, 600] as const
  scale = 100
  private duration = 0
  private peaks = new Float32Array()
  private film: Filmstrip | null = null
  private time = 0
  private editing: Editing | null = null
  private press = { time: 0, x: 0, y: 0 }
  private needsDrawing = false
  private readonly blocks = new Map<string, HTMLElement>()
  private readonly pictures = element('canvas')
  private readonly head = element('div', { className: 'playhead' })
  private readonly content = element('div', { className: 'track' }, this.pictures, this.head)

  constructor(
    private readonly root: HTMLElement,
    private readonly editor: Editor,
    private readonly seek: (time: number) => void,
    private readonly onZoom: () => void,
  ) {
    root.append(this.content)
    root.addEventListener('scroll', () => this.redraw())
    new ResizeObserver(() => this.redraw()).observe(root)
    root.addEventListener('wheel', (event) => this.wheel(event), { passive: false })
    this.content.addEventListener('pointerdown', (event) => event.button === 0 && this.pointerDown(event))
    this.content.addEventListener('pointermove', (event) => {
      const { part } = this.hit(this.point(event))
      this.content.style.cursor = part === 'background' || part === 'body' || part === 'word' ? '' : 'ew-resize'
    })
    this.content.addEventListener('contextmenu', (event) => this.menu(event))
    this.content.addEventListener('keydown', (event) => {
      const block = (event.target as HTMLElement).closest<HTMLElement>('[data-caption]')
      if (event.key !== 'Enter' || !block || this.editing) return
      event.preventDefault()
      event.stopPropagation()
      const { caption, word } = block.dataset
      this.edit(Number(caption), word === undefined ? null : Number(word))
    })
  }

  open(duration: number, peaks: Float32Array<ArrayBuffer>, video: InputVideoTrack, ratio: number) {
    this.endEditing()
    this.duration = duration
    this.peaks = peaks
    this.film = new Filmstrip(video, ratio, () => this.redraw())
    this.scale = Math.max(100, this.root.clientWidth / Math.max(duration, 0.1))
    this.root.scrollLeft = 0
    this.zoom(this.scale)
  }

  /** Keeps `x`, a place in the visible part, where it is. */
  zoom(scale: number, x = this.root.clientWidth / 2) {
    const time = (this.root.scrollLeft + x) / this.scale
    this.scale = Math.min(Math.max(scale, Timeline.range[0]), Timeline.range[1])
    this.content.style.width = `${this.duration * this.scale}px`
    this.root.scrollLeft = time * this.scale - x
    this.redraw()
    this.onZoom()
  }

  setTime(time: number, isPlaying: boolean) {
    if (time === this.time) return
    this.time = time
    const x = time * this.scale
    this.head.style.transform = `translateX(${x}px)`
    const { scrollLeft, clientWidth } = this.root
    if (isPlaying && (x < scrollLeft || x > scrollLeft + clientWidth * 0.92)) this.root.scrollLeft = x - clientWidth * 0.08
  }

  /** Brings the selected caption into view. */
  reveal() {
    const { caption } = this.editor
    if (!caption) return
    const { scrollLeft, clientWidth } = this.root
    const [from, to] = [caption.start * this.scale, caption.end * this.scale]
    if (from < scrollLeft) this.root.scrollLeft = from - 40
    else if (to > scrollLeft + clientWidth) this.root.scrollLeft = Math.min(from - 40, to - clientWidth + 40)
  }

  // Drawing

  redraw() {
    if (this.needsDrawing) return
    this.needsDrawing = true
    requestAnimationFrame(() => {
      this.needsDrawing = false
      this.drawPictures()
      this.drawBlocks()
      this.head.style.transform = `translateX(${this.time * this.scale}px)`
    })
  }

  /** Only visible captions have elements, so long videos stay fast. */
  private drawBlocks() {
    const from = (this.root.scrollLeft - 300) / this.scale
    const to = (this.root.scrollLeft + this.root.clientWidth + 300) / this.scale
    const { captions, selected, word: selectedWord } = this.editor
    const used = new Set<string>()
    captions.forEach((caption, index) => {
      if (caption.end < from || caption.start > to) return
      const text = caption.words.map((word) => word.text).join(' ')
      const block = this.block(`${index}`, caption, CAPTIONS, text, used)
      block.className = `caption${index === selected ? ' selected' : ''}${caption.style ? ' styled' : ''}`
      block.dataset.caption = `${index}`
      block.ariaLabel = `${text}, ${t('from {0} to {1}', clock(caption.start), clock(caption.end))}`
      block.title = caption.style ? `${text}\n${t('Own style')}` : text
      caption.words.forEach((word, wordIndex) => {
        const start = wordIndex === 0 ? caption.start : Math.min(Math.max(word.start, caption.start), caption.end)
        const end = Math.max(start, Math.min(caption.words[wordIndex + 1]?.start ?? caption.end, caption.end))
        const item = this.block(`${index}:${wordIndex}`, { start, end }, WORDS, word.text, used)
        item.className = `word${index === selected && wordIndex === selectedWord ? ' selected' : ''}`
        item.dataset.caption = `${index}`
        item.dataset.word = `${wordIndex}`
        const { highlight } = word
        item.style.setProperty('--mark', highlight && highlight.mode !== 'none' ? hex(highlight.color) : 'transparent')
      })
    })
    for (const [key, block] of this.blocks) {
      if (used.has(key)) continue
      block.remove()
      this.blocks.delete(key)
    }
    this.placeInput()
  }

  private block(key: string, range: { start: number; end: number }, lane: typeof CAPTIONS, text: string, used: Set<string>) {
    used.add(key)
    let block = this.blocks.get(key)
    if (!block) {
      block = element('div', { role: 'button', tabIndex: 0 }, element('span'))
      this.blocks.set(key, block)
      this.content.append(block)
    }
    block.firstElementChild!.textContent = text
    Object.assign(block.style, {
      left: `${range.start * this.scale}px`, width: `${Math.max(2, (range.end - range.start) * this.scale - 1)}px`,
      top: `${lane.top}px`, height: `${lane.height}px`,
    })
    return block
  }

  private drawPictures() {
    const { scrollLeft, clientWidth } = this.root
    const ratio = devicePixelRatio
    const [width, height] = [Math.round(clientWidth * ratio), PICTURES * ratio]
    if (this.pictures.width !== width || this.pictures.height !== height) {
      Object.assign(this.pictures, { width, height })
      Object.assign(this.pictures.style, { width: `${clientWidth}px`, height: `${PICTURES}px` })
    }
    const context = this.pictures.getContext('2d')!
    context.setTransform(ratio, 0, 0, ratio, 0, 0)
    context.clearRect(0, 0, clientWidth, PICTURES)
    const color = (name: string) => getComputedStyle(this.root).getPropertyValue(name)
    const end = Math.min(clientWidth, this.duration * this.scale - scrollLeft)

    const step = [0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800].find((step) => step * this.scale >= 64) ?? 3600
    context.font = '11px system-ui, sans-serif'
    context.fillStyle = color('--dim')
    for (let index = Math.floor(scrollLeft / this.scale / step); index * step * this.scale < scrollLeft + end; index++) {
      const x = index * step * this.scale - scrollLeft
      context.fillRect(x, RULER - 7, 1, 7)
      const total = index * step
      const seconds = (total % 60).toFixed(step < 1 ? 1 : 0).padStart(step < 1 ? 4 : 2, '0')
      context.fillText(`${Math.floor(total / 60)}:${seconds}`, x + 4, RULER - 7)
    }

    this.film?.draw(context, RULER, FILM - 2, this.scale, scrollLeft, end)

    context.fillStyle = color('--wave')
    const middle = RULER + FILM + WAVE / 2
    for (let x = -(scrollLeft % 3); x < end; x += 3) {
      const from = Math.max(0, Math.floor(((scrollLeft + x) / this.scale) * PEAKS_PER_SECOND))
      const to = Math.max(from + 1, Math.floor(((scrollLeft + x + 3) / this.scale) * PEAKS_PER_SECOND))
      let peak = 0
      for (let index = from; index < to; index++) peak = Math.max(peak, this.peaks[index] ?? 0)
      const bar = Math.max(1, Math.min(1, peak * 1.3) * (WAVE - 4))
      context.fillRect(x, middle - bar / 2, 2, bar)
    }
  }

  // Pointer

  private point(event: MouseEvent) {
    const { left, top } = this.content.getBoundingClientRect()
    return { x: event.clientX - left, y: event.clientY - top }
  }

  private timeAt(x: number) {
    return Math.min(Math.max(x / this.scale, 0), this.duration)
  }

  private hit({ x, y }: { x: number; y: number }): Target {
    const isWords = y >= WORDS.top - 2 && y <= WORDS.top + WORDS.height + 4
    const isCaptions = !isWords && y >= CAPTIONS.top - 3 && y < WORDS.top
    if (!isWords && !isCaptions) return { part: 'background' }
    let body: Target = { part: 'background' }
    let nearest: Target | null = null
    let best = Infinity
    const consider = (target: Target, edge: number, width: number, isInside: boolean) => {
      const distance = Math.abs(x - edge)
      if (distance > (isInside ? Math.min(8, width / 3) : 4) || distance >= best) return
      best = distance
      nearest = target
    }
    this.editor.captions.forEach((caption, index) => {
      const [left, right] = [caption.start * this.scale, caption.end * this.scale]
      if (right < x - 8 || left > x + 8) return
      const isInside = left <= x && x < right
      if (isInside) body = { part: 'body', caption: index }
      consider({ part: 'start', caption: index }, left, right - left, isInside)
      consider({ part: 'end', caption: index }, right, right - left, isInside)
      if (!isWords) return
      caption.words.forEach((word, wordIndex) => {
        const from = wordIndex === 0 ? left : Math.max(word.start * this.scale, left)
        const to = Math.min((caption.words[wordIndex + 1]?.start ?? caption.end) * this.scale, right)
        const isInWord = from <= x && x < to
        if (isInWord) body = { part: 'word', caption: index, word: wordIndex }
        if (wordIndex > 0) consider({ part: 'wordStart', caption: index, word: wordIndex }, from, to - from, isInWord)
      })
    })
    return nearest ?? body
  }

  private pointerDown(event: PointerEvent) {
    if (event.target instanceof HTMLInputElement) return
    this.endEditing()
    const { editor } = this
    const start = this.point(event)
    const isDouble = event.timeStamp - this.press.time < 400 && Math.hypot(event.clientX - this.press.x, event.clientY - this.press.y) < 5
    this.press = { time: isDouble ? 0 : event.timeStamp, x: event.clientX, y: event.clientY }
    const target = this.hit(start)
    const from = this.timeAt(start.x)
    const group = editor.newGroup()
    const origin = 'caption' in target ? editor.captions[target.caption]!.start : 0
    if (target.part === 'background') {
      if (start.y >= CAPTIONS.top) editor.select(null)
      this.seek(from)
    } else if (editor.selected !== target.caption) {
      editor.selected = target.caption
      editor.word = null
      editor.refresh()
    }
    let hasMoved = false
    let latest = event
    const move = () => {
      const time = this.timeAt(this.point(latest).x)
      const edge = Math.abs(time - this.time) * this.scale < 6 ? this.time : time
      switch (target.part) {
        case 'background': return this.seek(time)
        case 'body':
        case 'word': return editor.change(() => editor.engine.shift(target.caption, origin + time - from, group))
        case 'start':
        case 'end': return editor.change(() => editor.engine.moveEdge(target.caption, target.part === 'start', edge, group))
        case 'wordStart': return editor.change(() => editor.engine.moveWord(target.caption, target.word, edge, group))
      }
    }
    /** Dragging past the edge of the window scrolls the timeline. */
    const scroller = setInterval(() => {
      if (!hasMoved) return
      const { left, right } = this.root.getBoundingClientRect()
      const step = latest.clientX > right - 16 ? 14 : latest.clientX < left + 16 ? -14 : 0
      if (!step) return
      this.root.scrollLeft += step
      move()
    }, 30)
    drag(this.content, event, (event) => {
      latest = event
      if (!hasMoved && Math.abs(event.clientX - this.press.x) < 3) return
      hasMoved = true
      this.press.time = 0
      move()
    }, () => {
      clearInterval(scroller)
      if (!hasMoved) this.click(target, from, isDouble, start.y)
    })
  }

  private click(target: Target, time: number, isDouble: boolean, y: number) {
    const { editor } = this
    switch (target.part) {
      case 'background':
        if (isDouble && y >= CAPTIONS.top) this.add(time)
        return
      case 'word':
      case 'wordStart':
        editor.select(target.caption, target.word)
        if (isDouble) this.edit(target.caption, target.word)
        return
      default:
        editor.word = null
        if (target.part === 'body') this.seek(time)
        editor.refresh()
        if (isDouble) this.edit(target.caption)
    }
  }

  private wheel(event: WheelEvent) {
    if (event.ctrlKey || event.metaKey) {
      event.preventDefault()
      this.zoom(this.scale * Math.exp(-event.deltaY * 0.01), event.clientX - this.root.getBoundingClientRect().left)
    } else if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
      event.preventDefault()
      this.root.scrollLeft += event.deltaY
    }
  }

  private menu(event: MouseEvent) {
    if (event.target instanceof HTMLInputElement) return
    event.preventDefault()
    const { editor } = this
    if (editor.isLocked) return
    this.endEditing()
    const point = this.point(event)
    const target = this.hit(point)
    const items: MenuItem[] = []
    if (target.part === 'background') {
      const time = this.timeAt(point.x)
      items.push({ label: t('Add Caption Here'), disabled: !editor.engine.canInsert(time), run: () => this.add(time) })
    } else {
      const index = target.caption
      if (target.part === 'word' || target.part === 'wordStart') {
        const { word } = target
        editor.select(index, word)
        const own = editor.captions[index]!.words[word]!.highlight
        items.push(
          { label: t('Edit Word'), run: () => this.edit(index, word) },
          {
            label: t(own?.isPermanent ? 'Highlight Only When Spoken' : 'Highlight for Whole Caption'),
            run: () => editor.setHighlight({ isPermanent: !own?.isPermanent }),
          })
        if (own) items.push({ label: t('Restore Highlight from Style'), run: () => editor.setHighlight(null) })
        if (word > 0) items.push({ label: t('Split Caption Before This Word'), run: () => editor.split(index, word) })
        items.push(null)
      } else editor.select(index)
      items.push({ label: t('Edit Text'), run: () => this.edit(index) })
      if (editor.canMerge) items.push({ label: t('Merge with Next'), run: () => editor.merge() })
      items.push({
        label: t('Delete Caption'),
        run: () => {
          editor.word = null
          editor.remove()
        },
      })
    }
    showMenu(items, event.clientX, event.clientY)
  }

  // Text

  add(time: number) {
    const index = this.editor.add(time)
    if (index !== undefined) this.edit(index)
  }

  edit(index: number, word: number | null = null) {
    this.endEditing()
    const { editor } = this
    const caption = editor.captions[index]
    if (!caption || editor.isLocked) return
    editor.select(index, word)
    this.reveal()
    const original = word === null ? caption.words.map((word) => word.text).join(' ') : caption.words[word]!.text
    const input = element('input', { value: original, spellcheck: true, autocomplete: 'off', ariaLabel: t('Caption text') })
    this.editing = { caption: index, word, group: editor.newGroup(), original, input }
    input.oninput = () => this.type(input.value)
    input.onblur = () => this.endEditing()
    input.onkeydown = (event) => {
      event.stopPropagation()
      if (event.isComposing) return
      if (event.key === 'Enter') this.endEditing()
      else if (event.key === 'Escape') {
        this.type(original)
        this.endEditing()
      } else if (event.key === 'Tab') {
        event.preventDefault()
        const next = index + (event.shiftKey ? -1 : 1)
        this.endEditing()
        if (editor.captions[next]) this.edit(next)
      }
    }
    this.placeInput()
    this.content.append(input)
    input.focus({ preventScroll: true })
    input.select()
  }

  /** Every change starts from the text before the edit, so passing states while typing do not spoil the timing. */
  private type(text: string) {
    if (!this.editing) return
    const { caption, word, group } = this.editing
    const { editor } = this
    editor.change(() => word === null ? editor.engine.setText(caption, text, group) : editor.engine.setWord(caption, word, text, group))
  }

  endEditing() {
    const editing = this.editing
    if (!editing) return
    this.editing = null
    editing.input.remove()
    this.redraw()
  }

  private placeInput() {
    if (!this.editing) return
    const { caption: index, word, input } = this.editing
    const caption = this.editor.captions[index]
    if (!caption) return this.endEditing()
    const lane = word === null ? CAPTIONS : WORDS
    const start = word ? (caption.words[word]?.start ?? caption.start) : caption.start
    const end = word === null ? caption.end : (caption.words[word + 1]?.start ?? caption.end)
    Object.assign(input.style, {
      left: `${start * this.scale}px`, top: `${lane.top}px`, height: `${lane.height}px`,
      width: `${Math.max((end - start) * this.scale, word === null ? 280 : 130)}px`,
    })
  }
}

const hex = ({ red, green, blue }: { red: number; green: number; blue: number }) =>
  `rgb(${red * 255} ${green * 255} ${blue * 255})`

/** Small pictures of the video, loaded when they come into view. */
class Filmstrip {
  private readonly sink: CanvasSink
  private readonly pictures = new Map<number, CanvasImageSource | null>()
  private wanted: number[] = []
  private isLoading = false

  constructor(video: InputVideoTrack, private readonly ratio: number, private readonly onLoad: () => void) {
    this.sink = new CanvasSink(video, { height: 88, width: Math.max(2, Math.round(88 * ratio)), fit: 'fill' })
  }

  draw(context: CanvasRenderingContext2D, top: number, height: number, scale: number, scrollLeft: number, end: number) {
    const width = height * this.ratio
    // Powers of two, so that zooming can use pictures that are already loaded.
    const step = 2 ** Math.ceil(Math.log2(width / scale))
    this.wanted = []
    for (let index = Math.floor(scrollLeft / scale / step); index * step * scale < scrollLeft + end; index++) {
      const time = index * step
      const picture = this.pictures.get(time)
      if (picture === undefined) this.wanted.push(time)
      if (!picture) continue
      const x = time * scale - scrollLeft
      context.save()
      context.beginPath()
      context.rect(x, top, Math.min(step * scale, end - x), height)
      context.clip()
      for (let shift = 0; shift < step * scale; shift += width) context.drawImage(picture, x + shift, top, width, height)
      context.restore()
    }
    if (!this.isLoading) this.load()
  }

  private async load() {
    this.isLoading = true
    for (let time = this.wanted[0]; time !== undefined; time = this.wanted[0]) {
      const picture = await this.sink.getCanvas(time).catch(() => null)
      this.pictures.set(time, picture?.canvas ?? null)
      if (this.pictures.size > 800) this.pictures.delete(this.pictures.keys().next().value!)
      this.wanted.shift()
      this.onLoad()
      await new Promise(requestAnimationFrame)
    }
    this.isLoading = false
  }
}
