import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { CustomSource, type StreamTargetChunk } from 'mediabunny'
import type { NewFile, Source } from './files'
import { Canceled } from './media'
import type { SpeechEvent, SpeechRequest, SpeechResult } from './speech'

export const isDesktop = '__TAURI_INTERNALS__' in globalThis
export const isMac = /Mac/.test(navigator.userAgent)

type Opened = { id: number; name: string; path: string; size: number; url: string }

function toSource({ id, name, path, size, url }: Opened): Source {
  const address = `media://localhost/${id}`
  const read = async (start: number, end: number) => {
    const response = await fetch(address, { headers: { Range: `bytes=${start}-${end - 1}` } })
    if (response.status !== 206) throw new Error(`${name}: ${response.status}`)
    return new Uint8Array(await response.arrayBuffer())
  }
  return {
    name, path, size, url,
    text: async () => (await fetch(address)).text(),
    media: () => new CustomSource({ getSize: () => size, read, prefetchProfile: 'fileSystem' }),
    check: () => read(0, 1),
    close: () => {},
  }
}

async function write(path: string, source?: string): Promise<NewFile> {
  const id = await invoke<number>('begin_write', { path, source })
  return {
    name: path.split(/[/\\]/).pop()!,
    path,
    stream: new WritableStream<StreamTargetChunk>({
      write: ({ data, position }) => invoke('write_chunk', data, { headers: { file: String(id), position: String(position) } }),
    }),
    finish: () => invoke('finish_write', { id }),
    discard: () => invoke('cancel_write', { id }),
    again: () => write(path),
  }
}

const menuTexts = [
  'About smokey', 'Hide smokey', 'Hide Others', 'Quit smokey', 'File', 'Open Video or Project…', 'Save Project', 'Save Project As…',
  'Export MP4 Video…', 'Export SRT Captions…', 'Edit', 'Undo', 'Redo', 'Cut Text', 'Copy', 'Paste', 'Select All', 'Window', 'Minimize',
  'Full Screen',
]

/** What the desktop app can do and a browser cannot. */
export const native = {
  pick: async (onlyVideos: boolean) => (await invoke<Opened[]>('pick', { onlyVideos })).map(toSource),

  async create(name: string, near?: string) {
    const path = await invoke<string | null>('choose_target', { name, near })
    return path === null ? null : write(path, near)
  },

  write,

  open: async (paths: string[]) => (await invoke<Opened[]>('open_paths', { paths })).map(toSource),

  async findVideo(project: string, video: string, relative?: string) {
    const found = await invoke<Opened | null>('find_video', { project, video, relative })
    return found ? toSource(found) : undefined
  },

  reveal: (path: string) => invoke('reveal', { path }),

  /** Files opened with smokey, now and later, and files dropped on the window. */
  async onOpen(open: (files: Source[]) => void, over: (isOver: boolean) => void) {
    const pass = async (paths: string[]) => open(await native.open(paths))
    await listen<string[]>('opened', ({ payload }) => pass(payload))
    await getCurrentWebview().onDragDropEvent(({ payload }) => {
      over(payload.type === 'enter' || payload.type === 'over')
      if (payload.type === 'drop') pass(payload.paths)
    })
    const waiting = await invoke<string[]>('waiting_files')
    if (waiting.length) await pass(waiting)
  },

  onMenu: (choose: (id: string) => void) => listen<string>('menu', ({ payload }) => choose(payload)),
  setMenu: (t: (key: string) => string) => invoke('set_menu', { texts: Object.fromEntries(menuTexts.map((key) => [key, t(key)])) }),

  onClose: (mayClose: () => Promise<boolean>) => getCurrentWindow().onCloseRequested(async (event) => {
    if (!(await mayClose())) event.preventDefault()
  }),
  quit: () => getCurrentWindow().close(),

  hasSpeech: () => invoke<boolean>('has_native_speech'),

  async recognize({ audio, language, model }: SpeechRequest, signal: AbortSignal, report: (event: SpeechEvent) => void): Promise<SpeechResult> {
    const stop = await listen<SpeechEvent>('speech', ({ payload }) => report(payload))
    signal.addEventListener('abort', () => invoke('cancel_speech'))
    const started = performance.now()
    try {
      const body = new Uint8Array(audio.buffer as ArrayBuffer, audio.byteOffset, audio.byteLength)
      const result = await invoke<{ words: SpeechResult['words']; language: string }>('recognize', body, { headers: { model, language: language ?? '' } })
      return { ...result, loadTime: 0, speechTime: performance.now() - started }
    } catch (error) {
      throw signal.aborted ? new Canceled() : new Error(String(error))
    } finally {
      stop()
    }
  },
}
