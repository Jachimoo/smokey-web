import { isDesktop, native } from './desktop'
import type { Word } from './editor'
import { Canceled } from './media'

export type ModelName = 'fast' | 'balanced' | 'accurate'
/** Without a language the speech model finds out which one it is. */
export type SpeechRequest = { audio: Float32Array; pieces: Uint32Array; language: string | null; model: ModelName }
export type SpeechResult = { words: Word[]; language: string; loadTime: number; speechTime: number }
export type SpeechEvent =
  | { type: 'model'; loaded: number; total: number }
  | { type: 'detecting' }
  | { type: 'progress'; done: number }
  | ({ type: 'done' } & SpeechResult)
  | { type: 'error'; message: string }

/** Whether the desktop app recognizes speech itself, because its window has no WebGPU. */
export const isNative = isDesktop && await native.hasSpeech()

export const canRecognize = async () => isNative || Boolean(await navigator.gpu?.requestAdapter().catch(() => null))

/** Sizes of the models in MB. */
export const modelSizes: Record<ModelName, number> = isNative
  ? { accurate: 574, balanced: 190, fast: 60 }
  : { accurate: 565, balanced: 410, fast: 205 }

let worker: Worker | undefined

export function recognize(request: SpeechRequest, signal: AbortSignal, report: (event: SpeechEvent) => void) {
  if (isNative) return native.recognize(request, signal, report)
  worker ??= new Worker(new URL('./speech.worker.ts', import.meta.url), { type: 'module' })
  const current = worker
  return new Promise<SpeechResult>((resolve, reject) => {
    const fail = (error: Error) => {
      current.terminate()
      worker = undefined
      reject(error)
    }
    signal.addEventListener('abort', () => fail(new Canceled()))
    current.onmessage = ({ data }: MessageEvent<SpeechEvent>) => {
      if (data.type === 'done') resolve(data)
      else if (data.type === 'error') fail(new Error(data.message))
      else report(data)
    }
    current.onerror = (event) => fail(new Error(event.message))
    current.postMessage(request)
  })
}
