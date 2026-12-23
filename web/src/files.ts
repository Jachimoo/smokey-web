import { BlobSource, type Source as MediaSource } from 'mediabunny'
import { isDesktop, native } from './desktop'
import { element } from './dom'

export type FileKind = 'mp4' | 'srt' | 'json'

/** A file someone opened: from the browser, or from the disk in the desktop app. */
export type Source = {
  name: string
  size: number
  /** Only in the desktop app. Browsers do not tell where a file is. */
  path?: string
  url: string
  text(): Promise<string>
  media(): MediaSource
  /** Fails when the file has been moved, changed or deleted. */
  check(): Promise<unknown>
  close(): void
}

/** A file being written. Closing the stream finishes the writing, and `finish` hands the file over. */
export type NewFile = {
  name: string
  path?: string
  stream: WritableStream
  finish(): Promise<void>
  discard(): Promise<void>
  /** Opens the same file for writing once more. Safari and Firefox cannot do it. */
  again?: () => Promise<NewFile>
}

export function fromFile(file: File): Source {
  let url = ''
  return {
    name: file.name,
    size: file.size,
    get url() { return url ||= URL.createObjectURL(file) },
    text: () => file.text(),
    media: () => new BlobSource(file),
    check: () => file.slice(0, 1).arrayBuffer(),
    close: () => URL.revokeObjectURL(url),
  }
}

type SavePicker = (options: { suggestedName: string; types: unknown[] }) => Promise<FileSystemFileHandle>
const savePicker = (globalThis as { showSaveFilePicker?: SavePicker }).showSaveFilePicker?.bind(globalThis)

const types: Record<FileKind, { description: string; accept: Record<string, string[]> }> = {
  mp4: { description: 'MP4', accept: { 'video/mp4': ['.mp4'] } },
  srt: { description: 'SRT', accept: { 'application/x-subrip': ['.srt'] } },
  json: { description: 'JSON', accept: { 'application/json': ['.json'] } },
}

const VIDEOS = 'video/*,.mp4,.mov,.m4v,.webm,.mkv'
export const isProject = (file: { name: string }) => /\.json$/i.test(file.name)

export function pickFiles(onlyVideos = false): Promise<Source[]> {
  if (isDesktop) return native.pick(onlyVideos)
  return new Promise((resolve) => {
    const input = element('input', { type: 'file', accept: onlyVideos ? VIDEOS : `${VIDEOS},.json`, multiple: !onlyVideos })
    input.onchange = () => resolve([...input.files ?? []].map(fromFile))
    input.oncancel = () => resolve([])
    input.click()
  })
}

/** Resolves to nothing when the person cancels. Has to be called right after a click. */
export async function createFile(name: string, kind: FileKind, source: Source): Promise<NewFile | null> {
  if (isDesktop) return native.create(name, source.path)
  if (!savePicker) return temporaryFile(name)
  try {
    return await writeTo(await savePicker({ suggestedName: name, types: [types[kind]] }))
  } catch (error) {
    if ((error as Error).name === 'AbortError') return null
    throw error
  }
}

async function writeTo(handle: FileSystemFileHandle): Promise<NewFile> {
  const stream = await handle.createWritable()
  return {
    name: handle.name,
    stream,
    finish: async () => {},
    discard: () => stream.abort().catch(() => {}),
    again: () => writeTo(handle),
  }
}

const DAY = 86_400_000

/** Safari and Firefox cannot write to a chosen place, so the file goes to private storage and then to Downloads. */
export async function temporaryFile(name: string): Promise<NewFile & { read(): Promise<File> }> {
  const root = await navigator.storage.getDirectory()
  const folder = await root.getDirectoryHandle('exports', { create: true })
  for await (const old of folder.keys()) {
    if (Date.now() - Number(old) > DAY) await folder.removeEntry(old).catch(() => {})
  }
  const id = String(Date.now())
  const handle = await folder.getFileHandle(id, { create: true })
  const stream = await handle.createWritable()
  const discard = async () => {
    await stream.abort().catch(() => {})
    await folder.removeEntry(id).catch(() => {})
  }
  const finish = async () => {
    const link = element('a', { href: URL.createObjectURL(await handle.getFile()), download: name })
    link.click()
    setTimeout(() => URL.revokeObjectURL(link.href), 600_000)
  }
  return { name, stream, finish, discard, read: () => handle.getFile() }
}

export async function writeText(file: NewFile, text: string) {
  try {
    const writer = file.stream.getWriter()
    await writer.write({ type: 'write', position: 0, data: new TextEncoder().encode(text) })
    await writer.close()
    await file.finish()
  } catch (error) {
    await file.discard()
    throw error
  }
}
