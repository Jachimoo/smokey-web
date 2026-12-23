import {
  ALL_FORMATS, AudioBufferSink, BlobSource, BufferTarget, Conversion, Input, Mp4OutputFormat, Output, QUALITY_HIGH,
} from 'mediabunny'
import type { Engine } from './wasm/smokey_wasm'

export const RATE = 16000

export type Media = { file: File; width: number; height: number; duration: number; hdr: boolean; audio: Float32Array | null }

export async function withInput<T>(file: Blob, action: (input: Input) => Promise<T>) {
  const input = new Input({ source: new BlobSource(file), formats: ALL_FORMATS })
  try {
    return await action(input)
  } finally {
    input.dispose()
  }
}

export const open = (file: File) => withInput(file, async (input): Promise<Media> => {
  if (!(await input.canRead())) throw new Error('This file is not a video smokey can read. Try an MP4 or MOV file.')
  const video = await input.getPrimaryVideoTrack()
  if (!video) throw new Error('This file has no video track.')
  if (!(await video.canDecode())) throw new Error('This browser cannot decode the video in this file.')
  const [width, height, duration, hdr] = await Promise.all([
    video.getDisplayWidth(), video.getDisplayHeight(), input.computeDuration(), video.hasHighDynamicRange(),
  ])
  return { file, width, height, duration, hdr, audio: await readAudio(input, duration) }
})

/** The whole sound track as 16 kHz mono, which is what Whisper expects. */
async function readAudio(input: Input, duration: number) {
  const track = await input.getPrimaryAudioTrack()
  if (!track || !(await track.canDecode())) return null
  const result = new Float32Array(Math.ceil(duration * RATE))
  let batch: { buffer: AudioBuffer; timestamp: number }[] = []
  const flush = async () => {
    const [first, last] = [batch[0], batch.at(-1)]
    if (!first || !last) return
    const length = Math.ceil((last.timestamp + last.buffer.duration - first.timestamp) * RATE)
    const context = new OfflineAudioContext(1, Math.max(1, length), RATE)
    for (const { buffer, timestamp } of batch) {
      const source = new AudioBufferSourceNode(context, { buffer })
      source.connect(context.destination)
      source.start(Math.max(0, timestamp - first.timestamp))
    }
    const samples = (await context.startRendering()).getChannelData(0)
    const from = Math.round(first.timestamp * RATE)
    const visible = samples.subarray(Math.max(0, -from), Math.max(0, result.length - from))
    result.set(visible, Math.max(0, from))
    batch = []
  }
  for await (const { buffer, timestamp } of new AudioBufferSink(track).buffers()) {
    batch.push({ buffer, timestamp })
    if (timestamp - batch[0]!.timestamp > 20) await flush()
  }
  await flush()
  return result
}

/** Draws captions with the Rust renderer. The preview and the export share it, so they always look the same. */
export class CaptionPainter {
  private readonly canvas = new OffscreenCanvas(1, 1)
  private readonly context = this.canvas.getContext('2d')!
  private key = ''
  private place: { x: number; y: number } | null = null

  constructor(private readonly engine: Engine) {}

  reset() {
    this.key = ''
  }

  /** Returns true when the picture changed since the last call. */
  prepare(time: number) {
    const at = this.engine.at(time)
    const key = at ? at.join() : 'none'
    if (key === this.key) return false
    this.key = key
    this.place = null
    const overlay = at && this.engine.render(at[0]!, at[1]!)
    if (overlay) {
      this.canvas.width = overlay.width
      this.canvas.height = overlay.height
      this.context.putImageData(
        new ImageData(new Uint8ClampedArray(overlay.pixels()), overlay.width, overlay.height), 0, 0)
      this.place = { x: overlay.x, y: overlay.y }
      overlay.free()
    }
    return true
  }

  draw(target: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D) {
    if (this.place) target.drawImage(this.canvas, this.place.x, this.place.y)
  }
}

export const exportVideo = (media: Media, engine: Engine, report: (done: number) => void) => withInput(media.file, async (input) => {
  const target = new BufferTarget()
  const output = new Output({ format: new Mp4OutputFormat(), target })
  const canvas = new OffscreenCanvas(media.width, media.height)
  const context = canvas.getContext('2d', { alpha: false })!
  const painter = new CaptionPainter(engine)
  const conversion = await Conversion.init({
    input,
    output,
    video: {
      codec: 'avc',
      quality: QUALITY_HIGH,
      forceTranscode: true,
      allowTransformationMetadata: false,
      process(sample) {
        sample.draw(context, 0, 0, media.width, media.height)
        painter.prepare(sample.timestamp)
        painter.draw(context)
        return canvas
      },
    },
  })
  const lost = conversion.discardedTracks.find(({ track }) => track.type === 'video' || track.type === 'audio')
  if (lost) throw new Error(`This browser cannot export the ${lost.track.type} track of this file (${lost.reason}).`)
  conversion.onProgress = report
  await conversion.execute()
  if (!target.buffer) throw new Error('The export produced no file.')
  return new Blob([target.buffer], { type: 'video/mp4' })
})
