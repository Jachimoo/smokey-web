import { env, pipeline, type AutomaticSpeechRecognitionPipeline } from '@huggingface/transformers'
import runtime from 'onnxruntime-web/ort-wasm-simd-threaded.asyncify.wasm?url'
import { modelCache } from './modelcache'
import type { ModelName, SpeechEvent, SpeechRequest, Word } from './speech'

env.allowLocalModels = false
env.useCustomCache = true
env.customCache = modelCache
// Its threads start from the library's own file, which no longer exists after bundling. The GPU does the work anyway.
env.backends.onnx.wasm!.numThreads = 1
env.backends.onnx.wasm!.wasmPaths = { wasm: new URL(runtime, self.location.href).href }

const models = {
  fast: { id: 'onnx-community/whisper-base_timestamped', encoder: 'fp32', decoder: 'q4' },
  balanced: { id: 'onnx-community/whisper-small_timestamped', encoder: 'fp16', decoder: 'q4' },
  accurate: { id: 'onnx-community/whisper-large-v3-turbo_timestamped', encoder: 'q4f16', decoder: 'q4f16' },
} as const satisfies Record<ModelName, unknown>

const send = (event: SpeechEvent) => self.postMessage(event)
let loaded: { name: ModelName; run: AutomaticSpeechRecognitionPipeline } | undefined

async function load(name: ModelName) {
  if (loaded?.name === name) return loaded.run
  await loaded?.run.dispose()
  loaded = undefined
  const model = models[name]
  const run = await pipeline('automatic-speech-recognition', model.id, {
    device: 'webgpu',
    // The library loads the encoder as `encoder_model`, but looks up its size as `model`.
    dtype: { model: model.encoder, encoder_model: model.encoder, decoder_model_merged: model.decoder },
    progress_callback: (info) => {
      if (info.status === 'progress_total') send({ type: 'model', loaded: info.loaded, total: info.total })
    },
  })
  loaded = { name, run: run as AutomaticSpeechRecognitionPipeline }
  return loaded.run
}

async function transcribe({ audio, pieces, language, model }: SpeechRequest) {
  let clock = performance.now()
  const lap = () => -clock + (clock = performance.now())
  const run = await load(model)
  const loadTime = lap()
  const words: Word[] = []
  for (let index = 0; index < pieces.length; index += 2) {
    const [from, to] = [pieces[index]!, pieces[index + 1]!]
    send({ type: 'progress', done: from / audio.length })
    const output = await run(audio.subarray(from, to), { language, task: 'transcribe', return_timestamps: 'word' })
    for (const { text, timestamp } of [output].flat()[0]?.chunks ?? []) {
      const start = timestamp[0] + from / 16000
      words.push({ text, start, end: timestamp[1] === null ? start : timestamp[1] + from / 16000 })
    }
  }
  send({ type: 'done', words, loadTime, speechTime: lap() })
}

self.onmessage = (event: MessageEvent<SpeechRequest>) => {
  transcribe(event.data).catch((error) => send({ type: 'error', message: String(error?.message ?? error) }))
}
