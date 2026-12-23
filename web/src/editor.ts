import { t } from './i18n'
import type { Engine } from './wasm/smokey_wasm'

export type Rgba = { red: number; green: number; blue: number; alpha: number }
export type HighlightMode = 'none' | 'color' | 'box' | 'marker' | 'reveal'
export type Highlight = { mode: HighlightMode; color: Rgba; isPermanent: boolean }
export type Style = {
  fontFamily: string; bold: boolean; fontSize: number; uppercase: boolean
  textColor: Rgba; outlineColor: Rgba; outlineWidth: number
  backgroundEnabled: boolean; backgroundColor: Rgba; backgroundShape: 'block' | 'lines' | 'words'
  highlight: HighlightMode; highlightColor: Rgba; shadow: number
  horizontalPosition: number; verticalPosition: number; rotation: number
}
export type Word = { text: string; start: number; end: number; highlight?: Highlight }
export type Caption = { start: number; end: number; words: Word[]; style?: Style }
export type Placement = Pick<Style, 'horizontalPosition' | 'verticalPosition' | 'rotation'>

export type Playhead = { readonly time: number; seek(time: number): void; pause(): void }

/** Captions, the selection, and everything a person can do with them. */
export class Editor {
  captions: Caption[] = []
  selected: number | null = null
  word: number | null = null
  scope: 'film' | 'caption' = 'film'
  isLocked = false
  private groups = 0
  private latest = { key: '', at: 0, group: 0 }

  constructor(readonly engine: Engine, private readonly head: Playhead, private readonly onChange: () => void) {}

  get caption() {
    return this.selected === null ? undefined : this.captions[this.selected]
  }

  /** The caption the style panel changes, or nothing when it changes the whole video. */
  get styled() {
    return this.scope === 'caption' && this.selected !== null ? this.selected : undefined
  }

  get style(): Style {
    return this.engine.style(this.styled)
  }

  refresh() {
    this.captions = this.engine.captions()
    if (this.selected !== null && this.selected >= this.captions.length) this.selected = null
    if (this.selected === null || (this.word ?? 0) >= this.caption!.words.length) this.word = null
    this.onChange()
  }

  change<T>(action: () => T): T | undefined {
    if (this.isLocked) return undefined
    const result = action()
    this.refresh()
    return result
  }

  /** Changes with the same group are one undo step, and each starts from the state before the first one. */
  newGroup() {
    return ++this.groups
  }

  /** One continuous move of a slider or a color picker is one undo step. */
  private continuous(key: string) {
    const now = performance.now()
    const isSame = key === this.latest.key && now - this.latest.at < 700
    this.latest = { key, at: now, group: isSame ? this.latest.group : this.newGroup() }
    return this.latest.group
  }

  // Selection

  select(index: number | null, word: number | null = null) {
    this.selected = index
    this.word = word
    const range = word === null ? this.caption : this.caption?.words[word]
    if (range && index !== null) {
      const isInside = this.head.time >= range.start && this.head.time < range.end
      if (word !== null || !isInside) this.head.seek(Math.max(range.start, this.caption!.start) + 0.001)
    }
    this.onChange()
  }

  selectNeighbor(offset: number) {
    const { captions, head } = this
    let index: number
    if (this.selected !== null) index = this.selected + offset
    else if (offset > 0) index = captions.findIndex((caption) => caption.end > head.time)
    else index = captions.findLastIndex((caption) => caption.start <= head.time)
    if (captions[index]) this.select(index)
  }

  // Captions

  /** The selected caption, or the one under the playhead when that is a different one. */
  private get cutIndex() {
    const { time } = this.head
    const contains = (caption?: Caption) => caption !== undefined && time >= caption.start && time < caption.end
    if (contains(this.caption)) return this.selected!
    const index = this.captions.findIndex(contains)
    return index >= 0 ? index : this.selected
  }

  get canCut() {
    const index = this.cutIndex
    return index !== null && this.captions[index]!.words.length > 1
  }

  cut() {
    const index = this.cutIndex
    const word = index === null ? undefined : this.engine.splitPoint(index, this.head.time)
    if (index === null || word === undefined) return
    this.split(index, word)
    this.select(index + 1)
  }

  split(index: number, word: number) {
    this.change(() => this.engine.split(index, word))
    this.word = null
    this.onChange()
  }

  add(time: number) {
    const index = this.change(() => this.engine.insert(t('New caption'), time))
    if (index !== undefined) this.select(index)
    return index
  }

  get canMerge() {
    return this.selected !== null && this.selected < this.captions.length - 1
  }

  merge() {
    if (this.canMerge) this.change(() => this.engine.mergeWithNext(this.selected!))
  }

  /** Deletes the selected word, or the whole caption when no word is selected. */
  remove() {
    const { selected, word } = this
    if (selected === null || this.isLocked) return
    if (word !== null && this.caption!.words.length > 1) {
      this.word = null
      this.change(() => this.engine.removeWord(selected, word))
    } else {
      this.selected = null
      this.change(() => this.engine.remove(selected))
    }
  }

  setEdge(isStart: boolean) {
    if (this.selected !== null) this.change(() => this.engine.moveEdge(this.selected!, isStart, this.head.time, 0))
  }

  splitAgain() {
    this.selected = null
    this.change(() => this.engine.splitAgain())
  }

  undo() {
    this.change(() => this.engine.undo())
  }

  redo() {
    this.change(() => this.engine.redo())
  }

  // Style

  setStyle(change: Partial<Style>) {
    const group = this.continuous(Object.keys(change).join() + this.styled)
    this.change(() => this.engine.setStyle(this.styled, { ...this.style, ...change }, group))
  }

  applyPreset(preset: number) {
    this.change(() => this.engine.applyPreset(this.styled, preset))
  }

  removeStyle() {
    if (this.selected === null) return
    this.scope = 'film'
    this.change(() => this.engine.removeStyle(this.selected!))
  }

  place(placement: Partial<Placement>, group = 0) {
    this.change(() => this.engine.setStyle(this.styled, { ...this.style, ...placement }, group))
  }

  /** The word's own highlight, or the one a change starts from. */
  get highlight(): Highlight {
    const own = this.word === null ? undefined : this.caption?.words[this.word]?.highlight
    if (own) return own
    const style: Style = this.engine.style(this.selected ?? undefined)
    const inherits = style.highlight !== 'none' && style.highlight !== 'reveal'
    return { mode: inherits ? style.highlight : 'color', color: style.highlightColor, isPermanent: false }
  }

  setHighlight(change: Partial<Highlight> | null) {
    const { selected, word } = this
    if (selected === null || word === null) return
    const next = change ? { ...this.highlight, ...change } : undefined
    const group = change?.color ? this.continuous(`highlight ${selected} ${word}`) : 0
    this.change(() => this.engine.setHighlight(selected, word, next, group))
  }
}
