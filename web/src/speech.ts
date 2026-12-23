export type ModelName = 'fast' | 'balanced' | 'accurate'
export type Word = { text: string; start: number; end: number }
export type SpeechRequest = { audio: Float32Array; pieces: Uint32Array; language: string; model: ModelName }
export type SpeechResult = { words: Word[]; loadTime: number; speechTime: number }
export type SpeechEvent =
  | { type: 'model'; loaded: number; total: number }
  | { type: 'progress'; done: number }
  | ({ type: 'done' } & SpeechResult)
  | { type: 'error'; message: string }

export async function hasWebGPU() {
  return Boolean(await navigator.gpu?.requestAdapter().catch(() => null))
}

let worker: Worker | undefined

export function recognize(request: SpeechRequest, report: (event: SpeechEvent) => void) {
  worker ??= new Worker(new URL('./speech.worker.ts', import.meta.url), { type: 'module' })
  const current = worker
  return new Promise<SpeechResult>((resolve, reject) => {
    const fail = (message: string) => {
      current.terminate()
      worker = undefined
      reject(new Error(message))
    }
    current.onmessage = ({ data }: MessageEvent<SpeechEvent>) => {
      if (data.type === 'done') resolve(data)
      else if (data.type === 'error') fail(data.message)
      else report(data)
    }
    current.onerror = (event) => fail(event.message || 'Speech recognition stopped unexpectedly.')
    current.postMessage(request)
  })
}
