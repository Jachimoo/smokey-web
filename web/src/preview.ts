import { drag, element } from './dom'
import type { Editor } from './editor'
import type { CaptionPainter } from './media'

type Point = { x: number; y: number }
type Part = 'caption' | 'handle'

const SVG = 'http://www.w3.org/2000/svg'
const shape = (tag: string, className: string) => {
  const item = document.createElementNS(SVG, tag)
  item.setAttribute('class', className)
  return item
}

/** Shows the video with its caption, which can be dragged and rotated in place. */
export class Preview {
  static readonly zoomLevels = [0.125, 0.25, 0.5, 1, 1.5, 2]
  readonly video = element('video', { playsInline: true })
  private readonly overlay = element('canvas')
  private readonly stage = element('div', { className: 'stage' }, this.video, this.overlay)
  private readonly controls = document.createElementNS(SVG, 'svg')
  private readonly guides = shape('path', 'guides')
  private readonly outline = shape('path', 'outline')
  private readonly handle = shape('circle', 'handle')
  private size = { width: 16, height: 9 }
  private frame = { x: 0, y: 0, width: 0, height: 0 }
  private zoom: number | null = null
  /** The point of the video in the middle of the view, from 0 to 1. */
  private focus: Point = { x: 0.5, y: 0.5 }
  private hovered: Part | null = null
  private gesture: Part | null = null
  private shown = ''
  private pinch = 0

  constructor(
    private readonly root: HTMLElement,
    private readonly editor: Editor,
    private readonly painter: CaptionPainter,
    private readonly onZoom: (step: number) => void,
  ) {
    this.controls.append(this.guides, this.outline, this.handle)
    this.handle.setAttribute('r', '6')
    root.append(this.stage, this.controls)
    new ResizeObserver(() => this.layout()).observe(root)
    root.addEventListener('pointerdown', (event) => event.button === 0 && this.press(event))
    root.addEventListener('pointermove', (event) => { if (!this.gesture) this.hover(this.part(this.point(event))) })
    root.addEventListener('pointerleave', () => { if (!this.gesture) this.hover(null) })
    root.addEventListener('wheel', (event) => this.wheel(event), { passive: false })
  }

  open(url: string, width: number, height: number) {
    this.video.src = url
    this.size = { width, height }
    this.overlay.width = width
    this.overlay.height = height
    this.focus = { x: 0.5, y: 0.5 }
    this.layout()
  }

  setZoom(zoom: number | null) {
    if (zoom === null) this.focus = { x: 0.5, y: 0.5 }
    this.zoom = zoom
    this.layout()
  }

  /** How large the video is now relative to its pixels, also when it fits the window. */
  get shownZoom() {
    return this.zoom ?? (this.frame.width / this.size.width) * devicePixelRatio
  }

  draw() {
    if (this.painter.prepare(this.video.currentTime)) {
      const context = this.overlay.getContext('2d')!
      context.clearRect(0, 0, this.overlay.width, this.overlay.height)
      this.painter.draw(context)
      this.updateControls()
    }
    const shown = `${this.video.paused} ${this.editor.selected}`
    if (shown !== this.shown) {
      this.shown = shown
      this.updateControls()
    }
  }

  // Geometry

  private layout() {
    const { clientWidth, clientHeight } = this.root
    if (!clientWidth || !clientHeight) return
    const fit = Math.min((clientWidth - 24) / this.size.width, (clientHeight - 24) / this.size.height)
    const scale = this.zoom === null ? Math.max(fit, 0.01) : this.zoom / devicePixelRatio
    const [width, height] = [this.size.width * scale, this.size.height * scale]
    // The video can be panned only as far as its edges.
    const keep = (value: number, view: number, length: number) => {
      const slack = Math.max(0, 0.5 - view / 2 / length)
      return Math.min(Math.max(value, 0.5 - slack), 0.5 + slack)
    }
    this.focus = { x: keep(this.focus.x, clientWidth, width), y: keep(this.focus.y, clientHeight, height) }
    this.frame = { x: clientWidth / 2 - this.focus.x * width, y: clientHeight / 2 - this.focus.y * height, width, height }
    Object.assign(this.stage.style, {
      left: `${this.frame.x}px`, top: `${this.frame.y}px`, width: `${width}px`, height: `${height}px`,
    })
    this.updateControls()
  }

  private get canPan() {
    return this.frame.width > this.root.clientWidth + 0.5 || this.frame.height > this.root.clientHeight + 0.5
  }

  private point(event: MouseEvent): Point {
    const { left, top } = this.root.getBoundingClientRect()
    return { x: event.clientX - left, y: event.clientY - top }
  }

  /** The caption on the screen now, in view pixels. `angle` is in radians, clockwise. */
  private block() {
    const index = this.editor.engine.at(this.video.currentTime)?.[0]
    const block = index === undefined ? undefined : this.editor.engine.block(index)
    if (index === undefined || !block) return null
    const scale = this.frame.width / this.size.width
    const [x, y, width, height] = block as unknown as [number, number, number, number]
    return {
      index,
      center: { x: this.frame.x + x * scale, y: this.frame.y + y * scale },
      width: width * scale,
      height: height * scale,
      angle: (this.editor.engine.style(index).rotation * Math.PI) / 180,
    }
  }

  /** Above the caption, or below it when there is no room above. */
  private grip(block: NonNullable<ReturnType<Preview['block']>>): Point {
    const distance = block.height / 2 + 20
    const at = (side: number) => ({
      x: block.center.x + side * Math.sin(block.angle) * distance,
      y: block.center.y - side * Math.cos(block.angle) * distance,
    })
    const above = at(1)
    const isInside = above.x > 10 && above.y > 10 && above.x < this.root.clientWidth - 10 && above.y < this.root.clientHeight - 10
    return isInside ? above : at(-1)
  }

  private showsControls(index: number) {
    return this.video.paused && !this.editor.isLocked
      && (this.editor.selected === index || this.hovered !== null || this.gesture !== null)
  }

  private updateControls() {
    const block = this.block()
    const isVisible = block !== null && this.showsControls(block.index)
    this.controls.toggleAttribute('hidden', !isVisible)
    if (!block || !isVisible) return
    const { center, width, height, angle } = block
    const turn = (x: number, y: number) => {
      const [sine, cosine] = [Math.sin(angle), Math.cos(angle)]
      return `${center.x + x * cosine - y * sine} ${center.y + x * sine + y * cosine}`
    }
    const grip = this.grip(block)
    const edge = height / 2 / Math.hypot(grip.x - center.x, grip.y - center.y)
    const [w, h] = [width / 2, height / 2]
    this.outline.setAttribute('d', `M${turn(-w, -h)}L${turn(w, -h)}L${turn(w, h)}L${turn(-w, h)}Z`
      + `M${center.x + (grip.x - center.x) * edge} ${center.y + (grip.y - center.y) * edge}L${grip.x} ${grip.y}`)
    this.handle.setAttribute('cx', String(grip.x))
    this.handle.setAttribute('cy', String(grip.y))
    const { x, y, width: fw, height: fh } = this.frame
    const { horizontalPosition, verticalPosition } = this.editor.style
    const isMoving = this.gesture === 'caption'
    this.guides.setAttribute('d',
      (isMoving && horizontalPosition === 0.5 ? `M${x + fw / 2} ${y}V${y + fh}` : '')
      + (isMoving && verticalPosition === 0.5 ? `M${x} ${y + fh / 2}H${x + fw}` : ''))
  }

  // Pointer

  private part({ x, y }: Point): Part | null {
    const block = this.block()
    if (!block || this.editor.isLocked) return null
    const grip = this.grip(block)
    if (this.showsControls(block.index) && Math.hypot(x - grip.x, y - grip.y) < 12) return 'handle'
    const [dx, dy] = [x - block.center.x, y - block.center.y]
    const [sine, cosine] = [Math.sin(-block.angle), Math.cos(-block.angle)]
    const isInside = Math.abs(dx * cosine - dy * sine) <= block.width / 2 && Math.abs(dx * sine + dy * cosine) <= block.height / 2
    return isInside ? 'caption' : null
  }

  private hover(part: Part | null) {
    this.root.style.cursor = part === 'caption' ? 'grab' : part === 'handle' ? 'crosshair' : ''
    if (part === this.hovered) return
    this.hovered = part
    this.updateControls()
  }

  private press(event: PointerEvent) {
    const start = this.point(event)
    const part = this.part(start)
    const block = this.block()
    ;(document.activeElement as HTMLElement | null)?.blur()
    if (!part || !block) return this.pan(event, start)
    const { editor } = this
    this.video.pause()
    if (editor.selected !== block.index) editor.select(block.index)
    if (editor.captions[block.index]?.style && editor.scope !== 'caption') {
      editor.scope = 'caption'
      editor.refresh()
    }
    // Starts from where the caption is drawn, which can differ from its setting near the edges.
    const from = {
      horizontal: (block.center.x - this.frame.x) / this.frame.width,
      vertical: 1 - (block.center.y - this.frame.y) / this.frame.height,
      rotation: editor.style.rotation,
    }
    const group = editor.newGroup()
    let hasMoved = false
    this.root.style.cursor = part === 'caption' ? 'grabbing' : 'crosshair'
    drag(this.root, event, (event) => {
      const point = this.point(event)
      if (!hasMoved && Math.hypot(point.x - start.x, point.y - start.y) < 3) return
      hasMoved = true
      this.gesture = part
      if (part === 'caption') {
        const snap = (value: number, length: number) =>
          Math.abs(value - 0.5) * length < 6 ? 0.5 : Math.min(Math.max(value, 0), 1)
        editor.place({
          horizontalPosition: snap(from.horizontal + (point.x - start.x) / this.frame.width, this.frame.width),
          verticalPosition: snap(from.vertical - (point.y - start.y) / this.frame.height, this.frame.height),
        }, group)
      } else {
        const angle = (point: Point) => Math.atan2(point.y - block.center.y, point.x - block.center.x)
        const turned = from.rotation + ((angle(point) - angle(start)) * 180) / Math.PI
        editor.place({ rotation: snapRotation(turned, event.shiftKey) }, group)
      }
    }, (event) => {
      this.gesture = null
      this.hovered = null
      this.hover(this.part(this.point(event)))
      this.updateControls()
    })
  }

  private pan(event: PointerEvent, start: Point) {
    const focus = this.focus
    let hasMoved = false
    drag(this.root, event, (event) => {
      const point = this.point(event)
      if (!hasMoved && Math.hypot(point.x - start.x, point.y - start.y) < 3) return
      hasMoved = true
      if (!this.canPan) return
      this.root.style.cursor = 'grabbing'
      this.move(focus, point.x - start.x, point.y - start.y)
    }, () => {
      this.root.style.cursor = ''
      if (hasMoved) return
      if (this.video.paused) this.video.play()
      else this.video.pause()
    })
  }

  private move(from: Point, dx: number, dy: number) {
    this.focus = { x: from.x - dx / this.frame.width, y: from.y - dy / this.frame.height }
    this.layout()
  }

  /** The preview has fixed sizes, so a pinch moves between them step by step. */
  private wheel(event: WheelEvent) {
    if (event.ctrlKey || event.metaKey) {
      event.preventDefault()
      this.pinch -= event.deltaY
      if (Math.abs(this.pinch) < 25) return
      this.onZoom(Math.sign(this.pinch))
      this.pinch = 0
    } else if (this.canPan) {
      event.preventDefault()
      this.move(this.focus, -event.deltaX, -event.deltaY)
    }
  }
}

/** Whole degrees between -180 and 180. Catches at right angles, or at every 15° when `isCoarse`. */
export function snapRotation(rotation: number, isCoarse = false) {
  const turn = rotation - 360 * Math.round(rotation / 360)
  if (isCoarse) return Math.round(turn / 15) * 15
  const right = Math.round(turn / 90) * 90
  return Math.abs(turn - right) < 4 ? right : Math.round(turn)
}
