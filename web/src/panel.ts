import { element } from './dom'
import type { Editor, HighlightMode, Rgba, Style } from './editor'
import { t } from './i18n'
import { paint } from './media'
import { snapRotation } from './preview'
import { Engine } from './wasm/smokey_wasm'

type Numbers = { [K in keyof Style]: Style[K] extends number ? K : never }[keyof Style]
type Flags = { [K in keyof Style]: Style[K] extends boolean ? K : never }[keyof Style]
type Colors = { [K in keyof Style]: Style[K] extends Rgba ? K : never }[keyof Style]

const toHex = ({ red, green, blue }: Rgba) =>
  `#${[red, green, blue].map((value) => Math.round(value * 255).toString(16).padStart(2, '0')).join('')}`
const fromHex = (hex: string, alpha: number): Rgba => {
  const part = (at: number) => parseInt(hex.slice(at, at + 2), 16) / 255
  return { red: part(1), green: part(3), blue: part(5), alpha }
}

/** The style of the video, of one caption, and the highlight of one word. */
export class StylePanel {
  private updates: (() => void)[] = []

  constructor(private readonly root: HTMLElement, private readonly editor: Editor) {
    this.build()
  }

  update() {
    for (const update of this.updates) update()
  }

  /** Called again when the interface language changes. */
  build() {
    this.updates = []
    this.root.replaceChildren(
      this.scope(),
      this.section(t('Style'), this.presets()),
      this.section(t('Highlight'),
        this.choice(t('Current word'), modes(), () => this.editor.style.highlight, (highlight) => this.editor.setStyle({ highlight })),
        this.shownWhen(this.color(t('Color'), 'highlightColor'), () => this.editor.style.highlight !== 'none')),
      this.word(),
      this.section(t('Text'),
        this.choice(t('Font'), this.editor.engine.families().map((family) => [family, family]),
          () => this.editor.style.fontFamily, (fontFamily) => this.editor.setStyle({ fontFamily })),
        this.slider(t('Size'), 'fontSize', 24, 160, 1),
        this.toggle(t('Bold'), 'bold'),
        this.toggle(t('All caps'), 'uppercase'),
        this.color(t('Color'), 'textColor')),
      this.placement(),
      this.section(t('Outline, shadow and background'),
        this.slider(t('Outline width'), 'outlineWidth', 0, 16, 0.5),
        this.color(t('Outline color'), 'outlineColor'),
        this.slider(t('Shadow'), 'shadow', 0, 1, 0.01),
        this.toggle(t('Background'), 'backgroundEnabled'),
        this.shownWhen(element('div', { className: 'fields' },
          this.choice(t('Background shape'),
            [['block', t('One block')], ['lines', t('Separate lines')], ['words', t('Separate words')]],
            () => this.editor.style.backgroundShape, (backgroundShape) => this.editor.setStyle({ backgroundShape })),
          this.color(t('Background color'), 'backgroundColor'),
          this.range(t('Opacity'), 0, 1, 0.01, () => this.editor.style.backgroundColor.alpha,
            (alpha) => this.editor.setStyle({ backgroundColor: { ...this.editor.style.backgroundColor, alpha } }))),
        () => this.editor.style.backgroundEnabled)))
    this.update()
  }

  // Parts

  private scope() {
    const { editor } = this
    const tabs = ([['film', t('Whole video')], ['caption', t('This caption')]] as const).map(([scope, label]) => {
      const button = element('button', { textContent: label, onclick: () => { editor.scope = scope; editor.refresh() } })
      this.updates.push(() => {
        button.ariaPressed = String(scope === (editor.styled === undefined ? 'film' : 'caption'))
        button.disabled = scope === 'caption' && editor.selected === null
      })
      return button
    })
    const note = element('span')
    const remove = element('button', { textContent: t('Remove'), title: t('Return this caption to the video’s style'), onclick: () => editor.removeStyle() })
    this.updates.push(() => {
      const { caption } = editor
      remove.hidden = !caption?.style
      if (!caption) note.textContent = t('Select a caption on the timeline to change only its style.')
      else if (caption.style) {
        note.textContent = t(editor.scope === 'film' ? 'The selected caption has its own style and won’t change.' : 'Caption’s own style')
      } else {
        note.textContent = editor.scope === 'caption'
          ? t('Changes apply only to “{0}”.', caption.words.map((word) => word.text).join(' ')) : ''
      }
    })
    return element('section', {}, element('div', { className: 'tabs', role: 'group', ariaLabel: t('Apply style to') }, ...tabs),
      element('div', { className: 'note' }, note, remove))
  }

  private presets() {
    return element('div', { className: 'presets' }, ...Engine.presetNames().map((name, index) => {
      const picture = element('canvas')
      const sample = this.editor.engine.presetSample(index, t('Yellow boat'))
      if (sample) {
        Object.assign(picture, { width: 640, height: 220 })
        const place = { x: sample.x, y: sample.y }
        picture.getContext('2d')!.drawImage(paint(sample), place.x, place.y)
      }
      const button = element('button', { className: 'preset', onclick: () => this.editor.applyPreset(index) }, picture, element('span', { textContent: t(name) }))
      button.ariaLabel = t('{0} style', t(name))
      this.updates.push(() => { button.ariaPressed = String(this.editor.engine.currentPreset(this.editor.styled) === index) })
      return button
    }))
  }

  private word() {
    const { editor } = this
    const word = () => editor.word === null ? undefined : editor.caption?.words[editor.word]
    const name = element('strong')
    this.updates.push(() => { name.textContent = word()?.text ?? '' })
    const hint = element('p', { className: 'note', textContent: t('Click a word on the timeline to change only its highlight.') })
    const isOwn = () => word()?.highlight !== undefined
    return this.section(t('Selected word'),
      this.shownWhen(hint, () => !word()),
      this.shownWhen(element('div', { className: 'fields' }, name,
        this.choice<HighlightMode | ''>(t('Highlight'), [['', t('Same as style')], ...modes().filter(([mode]) => mode !== 'reveal')],
          () => word()?.highlight?.mode ?? '', (mode) => editor.setHighlight(mode ? { mode } : null)),
        this.shownWhen(element('div', { className: 'fields' },
          this.colorField(t('Color'), () => editor.highlight.color, (color) => editor.setHighlight({ color })),
          this.checkbox(t('For the whole caption'), () => isOwn() && editor.highlight.isPermanent, (isPermanent) => editor.setHighlight({ isPermanent }))),
        () => word()?.highlight?.mode !== 'none')),
      () => word() !== undefined))
  }

  private placement() {
    const { editor } = this
    const center = element('button', {
      textContent: t('Center'), title: t('Center the caption horizontally and straighten it'),
      onclick: () => editor.place({ horizontalPosition: 0.5, rotation: 0 }),
    })
    this.updates.push(() => { center.disabled = editor.style.horizontalPosition === 0.5 && editor.style.rotation === 0 })
    return this.section(t('Position'),
      this.range(t('Left or right'), 0, 1, 0.005, () => editor.style.horizontalPosition,
        (value) => editor.setStyle({ horizontalPosition: Math.abs(value - 0.5) < 0.012 ? 0.5 : value })),
      this.slider(t('Height in frame'), 'verticalPosition', 0, 1, 0.005),
      this.range(() => t('Rotation: {0}°', Math.round(editor.style.rotation)), -180, 180, 1, () => editor.style.rotation,
        (value) => editor.setStyle({ rotation: snapRotation(value) })),
      element('div', { className: 'note' }, element('span', { textContent: t('You can also drag captions on the video.') }), center))
  }

  // Fields

  private section(title: string, ...fields: Node[]) {
    return element('section', {}, element('h3', { textContent: title }), ...fields)
  }

  private shownWhen<T extends HTMLElement>(item: T, isShown: () => boolean) {
    this.updates.push(() => { item.hidden = !isShown() })
    return item
  }

  private field(label: string, input: HTMLElement, className = 'field') {
    return element('label', { className }, element('span', { textContent: label }), input)
  }

  private choice<T extends string>(label: string, options: (readonly [T, string])[], read: () => T, write: (value: T) => void) {
    const select = element('select', { onchange: () => write(select.value as T) }, ...options.map(([value, text]) => new Option(text, value)))
    this.updates.push(() => { select.value = read() })
    return this.field(label, select)
  }

  private range(label: string | (() => string), min: number, max: number, step: number, read: () => number, write: (value: number) => void) {
    const input = element('input', { type: 'range', min: String(min), max: String(max), step: String(step) })
    input.oninput = () => write(input.valueAsNumber)
    const field = this.field(typeof label === 'string' ? label : '', input, 'field wide')
    this.updates.push(() => {
      input.valueAsNumber = read()
      if (typeof label !== 'string') field.firstElementChild!.textContent = label()
    })
    return field
  }

  private slider(label: string, key: Numbers, min: number, max: number, step: number) {
    return this.range(label, min, max, step, () => this.editor.style[key], (value) => this.editor.setStyle({ [key]: value }))
  }

  private checkbox(label: string, read: () => boolean, write: (value: boolean) => void) {
    const input = element('input', { type: 'checkbox', onchange: () => write(input.checked) })
    this.updates.push(() => { input.checked = read() })
    return this.field(label, input)
  }

  private toggle(label: string, key: Flags) {
    return this.checkbox(label, () => this.editor.style[key], (value) => this.editor.setStyle({ [key]: value }))
  }

  private colorField(label: string, read: () => Rgba, write: (color: Rgba) => void) {
    const input = element('input', { type: 'color' })
    input.oninput = () => write(fromHex(input.value, read().alpha))
    this.updates.push(() => { input.value = toHex(read()) })
    return this.field(label, input)
  }

  private color(label: string, key: Colors) {
    return this.colorField(label, () => this.editor.style[key], (color) => this.editor.setStyle({ [key]: color }))
  }
}

const modes = (): (readonly [HighlightMode, string])[] => [
  ['none', t('None')], ['color', t('Color')], ['box', t('Box')], ['marker', t('Marker')], ['reveal', t('Gradual')],
]
