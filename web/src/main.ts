import init, { Engine, fontFiles, peaks, speechPieces } from './wasm/smokey_wasm'
import { isDesktop, isMac, native } from './desktop'
import { ask, failure, find, showMenu } from './dom'
import { Editor, type Word } from './editor'
import { createFile, fromFile, isProject, pickFiles, writeText, type NewFile, type Source } from './files'
import { chooseLanguage, chosenLanguage, clock, interfaceLanguages, languageName, localize, t } from './i18n'
import { Canceled, CaptionPainter, exportVideo, open, RATE, type Media } from './media'
import { StylePanel } from './panel'
import { Preview } from './preview'
import { canRecognize, modelSizes, recognize, type ModelName, type SpeechResult } from './speech'
import { PEAKS_PER_SECOND, Timeline } from './timeline'

const button = (id: string) => find<HTMLButtonElement>(id)
const select = (id: string) => find<HTMLSelectElement>(id)
const input = (id: string) => find<HTMLInputElement>(id)

/** Languages whose letters the caption fonts have. */
const spoken = ('bg bs ca cs cy da de el en es et eu fi fr gl hr hu id is it lt lv mk ms nl no pl pt ro ru sk sl sq sr sv tr uk vi').split(' ')
const models: [ModelName, string][] = [['accurate', 'Accurate ({0} MB)'], ['balanced', 'Balanced ({0} MB)'], ['fast', 'Fast, less exact ({0} MB)']]

localize(document)
await init()
const engine = new Engine()
await Promise.all((fontFiles() as [string, boolean, string][]).map(async ([family, bold, file]) => {
  const data = new Uint8Array(await (await fetch(`/fonts/${file}`)).arrayBuffer())
  return { family, bold, data }
})).then((fonts) => fonts.forEach(({ family, bold, data }) => engine.addFont(family, bold, data)))

let media: Media | null = null
/** Opens the file of the current project, so that saving again does not ask for a name. */
let projectFile: (() => Promise<NewFile>) | null = null
let savedPath: string | undefined
let detected: string | null = null
let job: AbortController | null = null

const painter = new CaptionPainter(engine)
const editor = new Editor(engine, {
  get time() { return video.currentTime },
  seek: (time) => { video.currentTime = time },
  pause: () => video.pause(),
}, () => {
  painter.reset()
  timeline.redraw()
  panel.update()
  updateButtons()
})
const preview = new Preview(find('view'), editor, painter, stepZoom)
const { video } = preview
const panel = new StylePanel(find('panel'), editor)
const timeline = new Timeline(find('timeline'), editor, (time) => { video.currentTime = time }, showScale)

// State of the window

function updateButtons() {
  const isBusy = job !== null
  const isEmpty = editor.captions.length === 0
  const disable = (id: string, isDisabled: boolean) => { button(id).disabled = isDisabled }
  for (const id of ['open', 'choose']) disable(id, isBusy)
  disable('save', isBusy || !media)
  disable('transcribe', isBusy || !media?.audio)
  disable('export', isBusy || isEmpty)
  disable('add', isBusy || !media || !engine.canInsert(video.currentTime))
  disable('cut', isBusy || !editor.canCut)
  disable('merge', isBusy || !editor.canMerge)
  disable('remove', isBusy || editor.selected === null)
  disable('split', isBusy || isEmpty)
  disable('undo', isBusy || !engine.canUndo)
  disable('redo', isBusy || !engine.canRedo)
  find('panel').inert = isBusy
  find('hint').hidden = isBusy || !isEmpty
  document.title = media ? `${engine.isDirty ? '• ' : ''}${media.file.name} – smokey` : 'smokey'
}

function say(text: string, options: { done?: number; isError?: boolean; path?: string } = {}) {
  const status = find('status')
  status.hidden = !text
  status.classList.toggle('error', options.isError ?? false)
  status.querySelector('span')!.textContent = text
  const progress = status.querySelector('progress')!
  progress.hidden = options.done === undefined
  progress.value = options.done ?? 0
  button('cancel').hidden = job === null
  button('dismiss').hidden = job !== null
  button('reveal').hidden = !options.path
  savedPath = options.path
}

/** One long task at a time. Captions cannot change while it runs. */
async function work<T>(action: (signal: AbortSignal) => Promise<T>): Promise<T | undefined> {
  if (job) return undefined
  timeline.endEditing()
  job = new AbortController()
  editor.isLocked = true
  updateButtons()
  let message: [string, { isError?: boolean }?] | null = null
  try {
    return await action(job.signal)
  } catch (error) {
    message = error instanceof Canceled ? [''] : [failure(error), { isError: true }]
    if (!(error instanceof Canceled)) console.error(error)
    return undefined
  } finally {
    job = null
    editor.isLocked = false
    if (message) say(...message)
    else if (find('status').querySelector('progress')!.hidden === false) say('')
    button('cancel').hidden = true
    button('dismiss').hidden = false
    updateButtons()
  }
}

// Files

async function confirmDiscard() {
  if (!media || !engine.isDirty) return true
  const answer = await ask(t('Your captions have unsaved changes'), t('If you don’t save the project, the changes will be lost.'),
    [t('Save Project'), t('Don’t Save'), t('Cancel')])
  return answer === 1 || (answer === 0 && (await saveProject()))
}

export const openVideo = (file: Source) => work(async () => {
  say(t('Opening video…'))
  const next = await open(file)
  media?.input.dispose()
  if (media?.file !== file) media?.file.close()
  media = next
  projectFile = null
  detected = null
  editor.selected = editor.word = null
  engine.openVideo(next.width, next.height, next.duration)
  find('empty').hidden = true
  for (const id of ['view', 'panel', 'controls', 'timeline']) find(id).hidden = false
  preview.open(file.url, next.width, next.height)
  timeline.open(next.duration, next.audio ? peaks(next.audio, RATE / PEAKS_PER_SECOND) as Float32Array<ArrayBuffer> : new Float32Array(),
    next.video, next.width / next.height)
  find('name').textContent = file.name
  editor.refresh()
  if (!next.audio) say(t('This video has no audio track, so there is nothing to transcribe.'), { isError: true })
  else say(next.hdr ? t('This is an HDR video. It will be exported in standard range, so its colors can change a little.') : '')
  return next
})

export async function openProject(file: Source, videos: Source[] = []) {
  let text = ''
  let info: { videoName: string; videoPath: string; videoRelativePath?: string; language?: string }
  try {
    text = await file.text()
    info = Engine.projectInfo(text)
  } catch (error) {
    const isNewer = error instanceof Error && error.message === 'newer'
    return say(t(isNewer ? 'This project was saved by a newer version of smokey.' : '“{0}” is not a valid project.', file.name), { isError: true })
  }
  let source: Source | undefined = videos[0]
  if (!source && file.path) source = await native.findVideo(file.path, info.videoPath, info.videoRelativePath)
  if (!source && media?.file.name === info.videoName) source = media.file
  if (!source) {
    const answer = await ask(t('This project needs the video “{0}”', info.videoName), t('Show where it is on this computer.'), [t('Choose File…'), t('Cancel')])
    if (answer === 0) [source] = await pickFiles(true)
  }
  if (!source || !(await openVideo(source))) return
  engine.openProject(text)
  const { path } = file
  if (path) projectFile = () => native.write(path)
  if (info.language && spoken.includes(info.language)) select('language').value = info.language
  showOptions()
  editor.refresh()
}

async function openFiles(files: Source[]) {
  if (job || files.length === 0 || !(await confirmDiscard())) return
  const project = files.find(isProject)
  const videos = files.filter((file) => !isProject(file))
  if (project) await openProject(project, videos)
  else await openVideo(videos[0]!)
}

const baseName = () => media!.file.name.replace(/\.[^.]+$/, '')
function saySaved(file: NewFile) {
  say(t('Saved “{0}”', file.name), { path: file.path })
}

/** Where the video is as seen from the project, when both are in the same folder or below it. */
function relativePath(project: string | undefined, video: string) {
  const folder = project?.replace(/[^/\\]*$/, '')
  return folder && video.startsWith(folder) ? video.slice(folder.length) : undefined
}

async function saveProject(asNew = false) {
  if (!media || job) return false
  timeline.endEditing()
  try {
    const file = projectFile && !asNew ? await projectFile() : await createFile(`${baseName()}.json`, 'json', media.file)
    if (!file) return false
    const place = media.file.path ?? media.file.name
    const text = engine.save(place, relativePath(file.path, place), select('language').value || undefined, () => crypto.randomUUID().toUpperCase())
    await writeText(file, text)
    projectFile = file.again ?? null
    engine.markSaved()
    updateButtons()
    saySaved(file)
    return true
  } catch (error) {
    say(t('Could not save the project: {0}', failure(error)), { isError: true })
    return false
  }
}

async function saveSrt() {
  if (!media || job || editor.captions.length === 0) return
  timeline.endEditing()
  try {
    const file = await createFile(`${baseName()}.srt`, 'srt', media.file)
    if (!file) return
    await writeText(file, engine.srt())
    saySaved(file)
  } catch (error) {
    say(t('Could not save the captions: {0}', failure(error)), { isError: true })
  }
}

async function saveVideo() {
  if (!media || job || editor.captions.length === 0) return
  try {
    const file = await createFile(`${baseName()} ${t('captions')}.mp4`, 'mp4', media.file)
    if (file) await makeVideo(file)
  } catch (error) {
    if (String(error) === 'source') say(t('Choose another name. The export cannot overwrite the original video.'), { isError: true })
    else say(t('Export failed: {0}', failure(error)), { isError: true })
  }
}

export async function makeVideo(file: NewFile) {
  const isDone = await work(async (signal) => {
    video.pause()
    say(t('Exporting video'), { done: 0 })
    try {
      await media!.file.check().catch(() => {
        throw new Error(t('Choose another name. The export cannot overwrite the original video.'))
      })
      await exportVideo(media!, engine, file.stream, signal, (done) => say(t('Exporting video'), { done }))
      await file.finish()
      return true
    } catch (error) {
      await file.discard()
      throw error instanceof Canceled ? error : new Error(t('Export failed: {0}', failure(error)))
    }
  })
  if (isDone) saySaved(file)
  return isDone
}

// Speech

export const transcribe = () => work(async (signal): Promise<SpeechResult> => {
  const audio = media!.audio!
  if (!(await canRecognize())) throw new Error(t('Speech recognition needs WebGPU, which this browser does not offer.'))
  const pieces = speechPieces(audio, RATE)
  if (pieces.length === 0) throw new Error(t('No speech was found in this video.'))
  say(t('Loading the speech model…'))
  navigator.storage?.persist?.().catch(() => {})
  const result = await recognize(
    { audio, pieces, language: select('language').value || detected, model: select('model').value as ModelName }, signal,
    (event) => {
      const size = (bytes: number) => Math.round(bytes / 1e6)
      if (event.type === 'model') say(t('Loading the speech model… {0} of {1} MB', size(event.loaded), size(event.total)), { done: event.loaded / event.total })
      else if (event.type === 'detecting') say(t('Detecting language…'))
      else if (event.type === 'progress') say(t('Transcribing'), { done: event.done })
    })
  if (!spoken.includes(result.language)) {
    throw new Error(t('This video seems to be in {0}, whose letters smokey cannot draw yet. If that is wrong, choose the language yourself.', languageName(result.language)))
  }
  if (!select('language').value) detected = result.language
  fillSelects()
  if (result.words.length === 0) throw new Error(t('No speech was found in this video.'))
  editor.selected = editor.word = null
  engine.setWords(result.words)
  editor.refresh()
  say('')
  return result
})

/** For the self-test: captions without the speech model. */
export function setWords(words: Word[]) {
  engine.setWords(words)
  editor.refresh()
}

export { editor, engine, timeline }

// Controls

function stepZoom(step: number) {
  const levels = Preview.zoomLevels
  const shown = preview.shownZoom
  const next = step > 0 ? levels.find((level) => level > shown * 1.01) : levels.findLast((level) => level < shown * 0.99)
  if (next !== undefined) setZoom(next)
}

function setZoom(zoom: number | null) {
  select('zoom').value = zoom === null ? '' : String(zoom)
  preview.setZoom(zoom)
}

const [lowest, highest] = Timeline.range.map(Math.log2) as [number, number]
function showScale() {
  input('scale').valueAsNumber = (Math.log2(timeline.scale) - lowest) / (highest - lowest)
}

function showOptions() {
  const options = engine.options() as { maxWords: number; maxLines: number }
  input('words').valueAsNumber = options.maxWords
  input('lines').valueAsNumber = options.maxLines
}

/** Selects are filled again after a change of the interface language, and keep their values. */
function fillSelects() {
  const fill = (id: string, options: [string, string][], fallback: string) => {
    const item = select(id)
    const value = item.options.length ? item.value : fallback
    item.replaceChildren(...options.map(([value, label]) => new Option(label, value)))
    item.value = value
    if (item.selectedIndex < 0) item.selectedIndex = 0
  }
  const languages = spoken.map((code): [string, string] => [code, languageName(code)]).sort((a, b) => a[1].localeCompare(b[1]))
  const automatic = detected ? `${t('Detect language')} (${languageName(detected)})` : t('Detect language')
  fill('language', [['', automatic], ...languages], localStorage.getItem('language') ?? '')
  fill('model', models.map(([name, label]) => [name, t(label, modelSizes[name])]), localStorage.getItem('model') ?? 'accurate')
  fill('zoom', [['', t('Fit')], ...Preview.zoomLevels.map((level): [string, string] => [String(level), `${level * 100}%`])], '')
  const own = (code: string) => new Intl.DisplayNames(code, { type: 'language' }).of(code)!
  fill('interface', [['', t('Same as system')], ...interfaceLanguages.map((code): [string, string] => [code, own(code)])], chosenLanguage())
}

fillSelects()
showOptions()
showScale()

for (const id of ['language', 'model']) select(id).onchange = () => localStorage.setItem(id, select(id).value)
select('zoom').onchange = () => setZoom(select('zoom').value ? Number(select('zoom').value) : null)
select('interface').onchange = () => {
  chooseLanguage(select('interface').value)
  localize(document)
  fillSelects()
  panel.build()
  timeline.redraw()
  if (isDesktop) native.setMenu(t)
}
input('scale').oninput = () => timeline.zoom(2 ** (lowest + input('scale').valueAsNumber * (highest - lowest)))

const chooseFiles = async () => openFiles(await pickFiles())
const togglePlay = () => (video.paused ? video.play() : video.pause())
const step = (frames: number) => {
  video.pause()
  video.currentTime = Math.min(Math.max(video.currentTime + frames / media!.frameRate, 0), media!.duration)
}

const click = (id: string, action: () => unknown) => { button(id).onclick = () => { action() } }
click('open', chooseFiles)
click('choose', chooseFiles)
click('save', () => saveProject())
click('transcribe', transcribe)
click('cancel', () => job?.abort())
click('dismiss', () => say(''))
click('reveal', () => savedPath && native.reveal(savedPath))
click('play', togglePlay)
click('add', () => timeline.add(video.currentTime))
click('cut', () => editor.cut())
click('merge', () => editor.merge())
click('remove', () => editor.remove())
click('undo', () => editor.undo())
click('redo', () => editor.redo())
click('export', () => {
  const { left, bottom } = button('export').getBoundingClientRect()
  showMenu([
    { label: t('MP4 Video with Captions…'), run: saveVideo },
    { label: t('SRT File…'), run: saveSrt },
    { label: t('Save Project As…'), run: () => saveProject(true) },
  ], left, bottom + 4)
})

const splitting = find('splitting')
splitting.addEventListener('toggle', (event) => {
  if (event.newState !== 'open') return
  const { left, top } = button('split').getBoundingClientRect()
  splitting.style.left = `${Math.min(left, innerWidth - splitting.offsetWidth - 8)}px`
  splitting.style.top = `${top - splitting.offsetHeight - 8}px`
})
splitting.onsubmit = (event) => {
  event.preventDefault()
  engine.setOptions(input('words').valueAsNumber, input('lines').valueAsNumber)
  splitting.hidePopover()
  editor.splitAgain()
}

// Buttons and sliders do not keep the focus after a click, so the shortcuts work right away.
let isPointer = false
document.addEventListener('pointerdown', () => { isPointer = true }, true)
document.addEventListener('keydown', () => { isPointer = false }, true)
document.addEventListener('mousedown', (event) => {
  if (!(event.target as Element).closest('button') || (event.target as Element).closest('dialog')) return
  timeline.endEditing()
  event.preventDefault()
})
document.addEventListener('change', (event) => {
  const target = event.target as HTMLElement
  if (isPointer && target.matches('select, input[type=range], input[type=checkbox]')) target.blur()
})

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
  openFiles([...event.dataTransfer?.files ?? []].map(fromFile))
})
addEventListener('beforeunload', (event) => { if (media && engine.isDirty) event.preventDefault() })

const plainKeys: Record<string, () => void> = {
  ' ': togglePlay,
  ArrowLeft: () => step(-1),
  ArrowRight: () => step(1),
  ArrowUp: () => { editor.selectNeighbor(-1); timeline.reveal() },
  ArrowDown: () => { editor.selectNeighbor(1); timeline.reveal() },
  Escape: () => editor.select(null),
  Backspace: () => editor.remove(),
  Delete: () => editor.remove(),
  Enter: () => { if (editor.selected !== null) timeline.edit(editor.selected, editor.word) },
  b: () => editor.cut(),
  n: () => timeline.add(video.currentTime),
  j: () => editor.merge(),
  '[': () => editor.setEdge(true),
  ']': () => editor.setEdge(false),
  '+': () => stepZoom(1),
  '=': () => stepZoom(1),
  '-': () => stepZoom(-1),
  0: () => setZoom(null),
}
const commandKeys: Record<string, (isShift: boolean) => void> = {
  z: (isShift) => (isShift ? editor.redo() : editor.undo()),
  y: () => editor.redo(),
  s: (isShift) => saveProject(isShift),
  o: chooseFiles,
  e: (isShift) => (isShift ? saveSrt() : saveVideo()),
}
document.addEventListener('keydown', (event) => {
  const target = event.target as HTMLElement
  const isCommand = event.metaKey || event.ctrlKey
  // In the desktop app on a Mac these shortcuts belong to the menu bar.
  if (isCommand && isDesktop && isMac) return
  if (event.altKey || document.querySelector('dialog[open]')) return
  if (!isCommand && target.matches('input, select, textarea')) return
  if (!isCommand && target.matches('button') && [' ', 'Enter'].includes(event.key)) return
  const key = event.key.length === 1 ? event.key.toLowerCase() : event.key
  if (!media && !(isCommand && key === 'o')) return
  const command = isCommand ? commandKeys[key] : undefined
  const plain = isCommand ? undefined : plainKeys[key]
  if (!command && !plain) return
  event.preventDefault()
  if (command) command(event.shiftKey)
  else if (!event.repeat || key.startsWith('Arrow')) plain!()
})

function undoOrRedo(isRedo: boolean) {
  if (document.activeElement?.matches('.track input')) document.execCommand(isRedo ? 'redo' : 'undo')
  else if (isRedo) editor.redo()
  else editor.undo()
}

const menu: Record<string, () => unknown> = {
  open: chooseFiles,
  save: () => saveProject(),
  'save-as': () => saveProject(true),
  export: saveVideo,
  'export-srt': saveSrt,
  undo: () => undoOrRedo(false),
  redo: () => undoOrRedo(true),
  quit: native.quit,
}
if (isDesktop) {
  await native.setMenu(t)
  await native.onMenu((id) => { if (!document.querySelector('dialog[open]')) menu[id]?.() })
  await native.onClose(async () => !document.querySelector('dialog[open]') && (await confirmDiscard()))
  await native.onOpen(openFiles, (isOver) => document.body.classList.toggle('over', isOver))
}

let wasPaused = true
let shownTime = -1
function tick() {
  if (media) {
    preview.draw()
    const { currentTime, paused } = video
    timeline.setTime(currentTime, !paused)
    if (currentTime !== shownTime || paused !== wasPaused) {
      find('time').textContent = `${clock(currentTime)} / ${clock(media.duration)}`
      if (paused !== wasPaused) button('play').textContent = paused ? '▶' : '❚❚'
      if (paused) updateButtons()
      ;[shownTime, wasPaused] = [currentTime, paused]
    }
  }
  requestAnimationFrame(tick)
}
updateButtons()
tick()

if (import.meta.env.DEV || import.meta.env.VITE_SELFTEST) import('./selftest').then((test) => test.start())
