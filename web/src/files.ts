import { element } from './dom'

export type FileKind = 'mp4' | 'srt' | 'json'

/** A file being written. Closing the stream finishes the writing, and `finish` hands the file over. */
export type NewFile = {
  name: string
  stream: WritableStream
  finish(): Promise<void>
  discard(): Promise<void>
}

type SavePicker = (options: { suggestedName: string; types: unknown[] }) => Promise<FileSystemFileHandle>
const savePicker = (globalThis as { showSaveFilePicker?: SavePicker }).showSaveFilePicker?.bind(globalThis)

const types: Record<FileKind, { description: string; accept: Record<string, string[]> }> = {
  mp4: { description: 'MP4', accept: { 'video/mp4': ['.mp4'] } },
  srt: { description: 'SRT', accept: { 'application/x-subrip': ['.srt'] } },
  json: { description: 'JSON', accept: { 'application/json': ['.json'] } },
}

export const VIDEOS = 'video/*,.mp4,.mov,.m4v,.webm,.mkv'
export const isProject = (file: File) => /\.json$/i.test(file.name)

export function pickFiles(accept: string, multiple = false) {
  return new Promise<File[]>((resolve) => {
    const input = element('input', { type: 'file', accept, multiple })
    input.onchange = () => resolve([...input.files ?? []])
    input.oncancel = () => resolve([])
    input.click()
  })
}

/** Resolves to nothing when the person cancels. Has to be called right after a click. */
export async function createFile(name: string, kind: FileKind, onHandle?: (handle: FileSystemFileHandle) => void): Promise<NewFile | null> {
  if (!savePicker) return temporaryFile(name)
  try {
    const handle = await savePicker({ suggestedName: name, types: [types[kind]] })
    onHandle?.(handle)
    return writeTo(handle)
  } catch (error) {
    if ((error as Error).name === 'AbortError') return null
    throw error
  }
}

export async function writeTo(handle: FileSystemFileHandle): Promise<NewFile> {
  const stream = await handle.createWritable()
  return { name: handle.name, stream, finish: async () => {}, discard: () => stream.abort().catch(() => {}) }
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
  const writer = file.stream.getWriter()
  await writer.write(new TextEncoder().encode(text))
  await writer.close()
  await file.finish()
}
