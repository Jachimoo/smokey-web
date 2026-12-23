import { ALL_FORMATS, BlobSource, CanvasSink, Input } from 'mediabunny'
import { getSrt, makeVideo, openFile, transcribe } from './main'

/**
 * Runs the whole path in the current browser: /?selftest=name.mp4&language=pl&model=fast
 * Reads .selftest/name.mp4 and saves the video, the captions and a report to .selftest/out.
 */
export async function run(params: URLSearchParams) {
  const source = params.get('selftest')!
  const label = params.get('label') ?? source.replace(/\.\w+$/, '')
  const report: Record<string, unknown> = { source, browser: navigator.userAgent }
  const put = (name: string, body: BodyInit) => fetch(`/__selftest/${name}`, { method: 'PUT', body })
  const errorText = () => document.querySelector('#status.error span')?.textContent ?? 'no result'
  try {
    for (const id of ['language', 'model']) {
      const value = params.get(id)
      if (value) (document.getElementById(id) as HTMLSelectElement).value = value
    }
    const blob = await (await fetch(`/__selftest/${source}`)).blob()
    let clock = performance.now()
    const lap = () => Math.round(-clock + (clock = performance.now()))
    const media = await openFile(new File([blob], source))
    if (!media) throw new Error(errorText())
    Object.assign(report, { openMs: lap(), width: media.width, height: media.height, duration: media.duration, hdr: media.hdr })

    const speech = await transcribe()
    if (!speech) throw new Error(errorText())
    Object.assign(report, {
      loadMs: Math.round(speech.loadTime), speechMs: Math.round(speech.speechTime),
      text: speech.words.map((word) => word.text.trim()).join(' '), words: speech.words,
    })
    await put(`${label}.srt`, getSrt())

    if (params.get('export') !== 'no') {
      lap()
      const result = await makeVideo()
      if (!result) throw new Error(errorText())
      Object.assign(report, { exportMs: lap(), exportBytes: result.size, output: await describe(result) })
      await put(`${label}.mp4`, result)
    }
    report.ok = true
  } catch (error) {
    report.error = String(error)
  }
  await put(`${label}.json`, JSON.stringify(report, null, 1))
  document.title = report.ok ? 'selftest ok' : 'selftest failed'
}

async function describe(file: Blob) {
  using input = new Input({ source: new BlobSource(file), formats: ALL_FORMATS })
  const video = (await input.getPrimaryVideoTrack())!
  const audio = await input.getPrimaryAudioTrack()
  let frames = 0
  for await (const _ of new CanvasSink(video, { width: 64 }).canvases()) frames++
  return {
    frames, width: await video.getDisplayWidth(), height: await video.getDisplayHeight(),
    duration: await input.computeDuration(), audio: audio ? await audio.getCodec() : null,
  }
}
