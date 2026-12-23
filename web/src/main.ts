import init, { Engine, peaks, speechPieces } from './wasm/smokey_wasm'
import { CaptionPainter, exportVideo, open, RATE, type Media } from './media'
import { hasWebGPU, recognize, type ModelName, type SpeechResult } from './speech'
import { PEAKS_PER_SECOND, Timeline, type Caption } from './timeline'

const find = <T extends HTMLElement>(id: string) => document.getElementById(id) as T
const video = find<HTMLVideoElement>('video')
const overlay = find<HTMLCanvasElement>('overlay')
const language = find<HTMLSelectElement>('language')
const model = find<HTMLSelectElement>('model')
const status = find('status')
const progress = status.querySelector('progress')!
const button = (id: string) => find<HTMLButtonElement>(id)

const codes = ['en', 'pl', 'de', 'fr', 'es', 'it', 'pt', 'uk', 'cs', 'sk', 'ru', 'nl', 'sv']
const names = new Intl.DisplayNames('en', { type: 'language' })
language.append(...codes.map((code) => new Option(names.of(code), code)))
language.value = codes.find((code) => navigator.language.startsWith(code)) ?? 'en'

const ready = (async () => {
  const [font] = await Promise.all([fetch('/NunitoSans-Bold.ttf').then((file) => file.arrayBuffer()), init()])
  const engine = new Engine(new Uint8Array(font))
  return { engine, painter: new CaptionPainter(engine) }
})()
const { engine, painter } = await ready

let media: Media | null = null
let captions: Caption[] = []
let busy = false

const timeline = new Timeline(find('timeline'), {
  seek(time) {
    video.currentTime = time
  },
  edit: (index, text) => change(() => engine.setText(index, text)),
  moveEdge: (index, isStart, time) => change(() => engine.moveEdge(index, isStart, time)),
})

function change(action: () => void) {
  if (busy) return
  action()
  refresh()
}

function refresh() {
  captions = engine.captions()
  timeline.update(captions)
  painter.reset()
  draw()
  updateButtons()
}

function updateButtons() {
  button('open').disabled = busy
  button('transcribe').disabled = busy || !media?.audio
  for (const id of ['srt', 'export', 'undo', 'remove']) button(id).disabled = busy || captions.length === 0
  button('undo').disabled = busy || !media
}

function draw() {
  if (!painter.prepare(video.currentTime)) return
  const context = overlay.getContext('2d')!
  context.clearRect(0, 0, overlay.width, overlay.height)
  painter.draw(context)
}

function say(text: string, done?: number, isError = false) {
  status.hidden = !text
  status.classList.toggle('error', isError)
  status.querySelector('span')!.textContent = text
  progress.hidden = done === undefined
  progress.value = done ?? 0
}

async function work<T>(action: () => Promise<T>) {
  if (busy) return
  busy = true
  updateButtons()
  try {
    return await action()
  } catch (error) {
    console.error(error)
    say(error instanceof Error ? error.message : String(error), undefined, true)
  } finally {
    busy = false
    updateButtons()
  }
}

export const openFile = (file: File) => work(async () => {
  say(`Reading ${file.name}…`)
  const next = await open(file)
  URL.revokeObjectURL(video.src)
  video.src = URL.createObjectURL(file)
  media = next
  engine.openVideo(next.width, next.height, next.duration)
  overlay.width = next.width
  overlay.height = next.height
  find('stage').style.setProperty('--ratio', String(next.width / next.height))
  find('name').textContent = file.name
  find('empty').hidden = true
  for (const id of ['stage', 'controls', 'timeline']) find(id).hidden = false
  timeline.open(next.duration, next.audio ? peaks(next.audio, RATE / PEAKS_PER_SECOND) : new Float32Array())
  refresh()
  if (!next.audio) say('This video has no sound smokey can read, so there is nothing to transcribe.', undefined, true)
  else say(next.hdr ? 'This is an HDR video. This prototype exports it in standard range, so colors will change.' : '')
  return next
})

export const transcribe = () => work(async (): Promise<SpeechResult> => {
  const audio = media!.audio!
  if (!(await hasWebGPU())) throw new Error('Speech recognition needs WebGPU, which this browser does not offer.')
  const pieces = speechPieces(audio, RATE)
  if (pieces.length === 0) throw new Error('This video is silent.')
  say('Loading the speech model…')
  navigator.storage.persist?.().catch(() => {})
  const result = await recognize(
    { audio, pieces, language: language.value, model: model.value as ModelName },
    (event) => {
      if (event.type === 'model') {
        const size = (bytes: number) => Math.round(bytes / 1e6)
        say(`Loading the speech model… ${size(event.loaded)} of ${size(event.total)} MB`, event.loaded / event.total)
      } else if (event.type === 'progress') say('Recognizing speech…', event.done)
    })
  engine.setWords(result.words)
  refresh()
  if (captions.length === 0) throw new Error('No speech was found. Check the language and try again.')
  say('')
  return result
})

export const makeVideo = () => work(async () => {
  video.pause()
  say('Exporting…', 0)
  const blob = await exportVideo(media!, engine, (done) => say('Exporting…', done))
  say('')
  return blob
})

export const getSrt = () => engine.srt()

function save(blob: Blob, extension: string) {
  const link = document.createElement('a')
  link.href = URL.createObjectURL(blob)
  link.download = `${media!.file.name.replace(/\.[^.]+$/, '')} captions.${extension}`
  link.click()
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000)
}

const remove = () => timeline.selected !== null && change(() => engine.remove(timeline.selected!))
const undo = () => change(() => engine.undo())
const togglePlay = () => (video.paused ? video.play() : video.pause())

button('open').onclick = find('empty').onclick = () => find('file').click()
find<HTMLInputElement>('file').onchange = ({ target }) => {
  const input = target as HTMLInputElement
  if (input.files?.[0]) openFile(input.files[0])
  input.value = ''
}
button('transcribe').onclick = () => transcribe()
button('export').onclick = async () => {
  const blob = await makeVideo()
  if (blob) save(blob, 'mp4')
}
button('srt').onclick = () => save(new Blob([getSrt()], { type: 'application/x-subrip' }), 'srt')
button('play').onclick = togglePlay
button('undo').onclick = undo
button('remove').onclick = remove
button('in').onclick = () => timeline.zoomBy(1.4)
button('out').onclick = () => timeline.zoomBy(1 / 1.4)

document.addEventListener('dragover', (event) => {
  event.preventDefault()
  document.body.classList.add('over')
})
document.addEventListener('dragleave', (event) => {
  if (!event.relatedTarget) document.body.classList.remove('over')
})
document.addEventListener('drop', (event) => {
  event.preventDefault()
  document.body.classList.remove('over')
  const file = event.dataTransfer?.files[0]
  if (file) openFile(file)
})
document.addEventListener('keydown', (event) => {
  if (!media || (event.target as HTMLElement).matches('input, select')) return
  if (event.key === ' ' && !(event.target as HTMLElement).matches('header button')) togglePlay()
  else if (event.key === 'Backspace' || event.key === 'Delete') remove()
  else if (event.key === 'z' && (event.metaKey || event.ctrlKey)) undo()
  else return
  event.preventDefault()
})

function clock(time: number) {
  return `${Math.floor(time / 60)}:${(time % 60).toFixed(1).padStart(4, '0')}`
}

function tick() {
  if (media) {
    draw()
    timeline.setTime(video.currentTime, !video.paused)
    button('play').textContent = video.paused ? '▶' : '❚❚'
    find('time').textContent = `${clock(video.currentTime)} / ${clock(media.duration)}`
  }
  requestAnimationFrame(tick)
}
tick()

if (import.meta.env.DEV && location.search.startsWith('?selftest')) {
  import('./selftest').then((test) => test.run(new URLSearchParams(location.search)))
}
