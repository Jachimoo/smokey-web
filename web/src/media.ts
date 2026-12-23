import {
  ALL_FORMATS, AudioBufferSink, Conversion, Input, Mp4OutputFormat, Output, QUALITY_HIGH, StreamTarget,
  type InputVideoTrack,
} from 'mediabunny'
import { isDesktop, isMac } from './desktop'
import type { Source } from './files'
import { t } from './i18n'
import type { Engine, Overlay } from './wasm/smokey_wasm'

export const RATE = 16000

export type Media = {
  file: Source; input: Input; video: InputVideoTrack
  width: number; height: number; duration: number; frameRate: number; hdr: boolean
  audio: Float32Array<ArrayBuffer> | null
}

/** Someone pressed Cancel, so there is nothing to report. */
export class Canceled extends Error {}

const read = (file: Source) => new Input({ source: file.media(), formats: ALL_FORMATS })

export async function withInput<T>(file: Source, action: (input: Input) => Promise<T>) {
  const input = read(file)
  try {
    return await action(input)
  } finally {
    input.dispose()
  }
}

/** The caller disposes `input` when the video is no longer needed. */
export async function open(file: Source): Promise<Media> {
  const input = read(file)
  try {
    if (!(await input.canRead())) throw new Error(t('Could not read “{0}”. MP4 and MOV videos are supported.', file.name))
    const video = await input.getPrimaryVideoTrack()
    if (!video) throw new Error(t('This file has no video track.'))
    if (!(await video.canDecode())) throw new Error(t('This browser cannot decode the video in this file.'))
    const [width, height, duration, hdr, stats] = await Promise.all([
      video.getDisplayWidth(), video.getDisplayHeight(), input.computeDuration(), video.hasHighDynamicRange(),
      video.computePacketStats(60),
    ])
    const frameRate = stats.averagePacketRate || 30
    return { file, input, video, width, height, duration, frameRate, hdr, audio: await readAudio(input, duration) }
  } catch (error) {
    input.dispose()
    throw error
  }
}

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

/** Turns the pixels from Rust into a picture and frees them. */
export function paint(overlay: Overlay, canvas = new OffscreenCanvas(1, 1)) {
  canvas.width = overlay.width
  canvas.height = overlay.height
  const pixels = new Uint8ClampedArray(overlay.pixels() as Uint8Array<ArrayBuffer>)
  canvas.getContext('2d')!.putImageData(new ImageData(pixels, overlay.width, overlay.height), 0, 0)
  overlay.free()
  return canvas
}

/** Draws captions with the Rust renderer. The preview and the export share it, so they always look the same. */
export class CaptionPainter {
  private readonly canvas = new OffscreenCanvas(1, 1)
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
      this.place = { x: overlay.x, y: overlay.y }
      paint(overlay, this.canvas)
    }
    return true
  }

  draw(target: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D) {
    if (this.place) target.drawImage(this.canvas, this.place.x, this.place.y)
  }
}

/** The encoder of WebKitGTK uses all it is allowed, so a small video would become many times larger. */
function bitrate({ file, duration, width, height }: Media) {
  const high = 13e6 * (width * height / (1920 * 1080)) ** 0.95
  return Math.round(Math.min(Math.max((2 * 8 * file.size) / duration, high / 5), high))
}

/** Writes the video piece by piece, so its length is not limited by memory. */
export const exportVideo = (
  media: Media, engine: Engine, stream: WritableStream, signal: AbortSignal, report: (done: number) => void,
) => withInput(media.file, async (input) => {
  const output = new Output({ format: new Mp4OutputFormat(), target: new StreamTarget(stream, { chunked: true }) })
  const canvas = new OffscreenCanvas(media.width, media.height)
  const context = canvas.getContext('2d', { alpha: false })!
  const painter = new CaptionPainter(engine)
  const conversion = await Conversion.init({
    input,
    output,
    video: {
      codec: 'avc',
      ...(isDesktop && !isMac ? { bitrate: bitrate(media) } : { quality: QUALITY_HIGH }),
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
  if (lost) throw new Error(t('This browser cannot export this video ({0}).', `${lost.track.type}: ${lost.reason}`))
  conversion.onProgress = report
  signal.addEventListener('abort', () => conversion.cancel())
  try {
    await conversion.execute()
  } catch (error) {
    throw signal.aborted ? new Canceled() : error
  }
})
