import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { defineConfig, type Plugin } from 'vite'

/** Lets src/selftest.ts read test videos and save its results. Exists only in the dev server. */
const selftest: Plugin = {
  name: 'selftest',
  apply: 'serve',
  configureServer(server) {
    server.middlewares.use('/__selftest/', async (request, response) => {
      const name = decodeURIComponent((request.url ?? '').replace(/^\/|\?.*$/g, ''))
      if (!/^[\w-]+\.(mp4|mov|json|srt)$/.test(name) || request.headers['sec-fetch-site'] !== 'same-origin') {
        response.statusCode = 400
        return response.end()
      }
      try {
        if (request.method === 'PUT') {
          const parts: Buffer[] = []
          for await (const part of request) parts.push(part)
          await mkdir('.selftest/out', { recursive: true })
          await writeFile(`.selftest/out/${name}`, Buffer.concat(parts))
          return response.end()
        }
        response.end(await readFile(`.selftest/${name}`))
      } catch {
        response.statusCode = 404
        response.end()
      }
    })
  },
}

export default defineConfig({
  plugins: [selftest],
  server: { port: 5188, strictPort: true },
  preview: { port: 5188, strictPort: true },
  worker: { format: 'es' },
  build: { target: 'es2023', chunkSizeWarningLimit: 4000 },
  optimizeDeps: { exclude: ['@huggingface/transformers'] },
})
