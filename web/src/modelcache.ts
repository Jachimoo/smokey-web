/**
 * Keeps model files in the browser's private file system.
 * Chromium silently refuses to keep the largest ones in the Cache API, so they were downloaded every time.
 */
const folder = () => navigator.storage.getDirectory().then((root) => root.getDirectoryHandle('models', { create: true }))
const name = (key: RequestInfo | URL) => encodeURIComponent(key instanceof Request ? key.url : String(key))

export const modelCache = {
  async match(key: RequestInfo | URL) {
    try {
      const file = await (await (await folder()).getFileHandle(name(key))).getFile()
      if (file.size === 0) return undefined
      return new Response(file, { headers: { 'content-length': String(file.size) } })
    } catch {
      return undefined
    }
  },

  /** The content appears only after a complete write, so an interrupted download leaves an empty file. */
  async put(key: RequestInfo | URL, response: Response) {
    const handle = await (await folder()).getFileHandle(name(key), { create: true })
    await response.body!.pipeTo(await handle.createWritable())
  },
}
