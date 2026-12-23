import { CanvasSink } from 'mediabunny'
import { temporaryFile } from './files'
import { engine, makeVideo, openVideo, transcribe } from './main'
import { withInput } from './media'
import { modelCache } from './modelcache'

/**
 * Runs the whole path in the current browser: /?selftest=name.mp4&language=pl&model=fast
 * Reads .selftest/name.mp4 and saves the video, the captions and a report to .selftest/out.
 */
export async function run(params: URLSearchParams) {
  const source = params.get('selftest')!
  const label = params.get('label') ?? source.replace(/\.\w+$/, '')
  const report: Record<string, unknown> = { source, browser: navigator.userAgent }
  const put = (name: string, body: BodyInit) => fetch(`/__selftest/${name}`, { method: 'PUT', body })
  if (params.has('storage')) {
    await put(`${label}-storage.json`, JSON.stringify(await checkStorage(), null, 1))
    return
  }
  const errorText = () => document.querySelector('#status.error span')?.textContent ?? 'no result'
  const started = performance.now()
  const seconds = () => Math.round((performance.now() - started) / 1000)
  const problems: string[] = []
  addEventListener('error', (event) => problems.push(event.message))
  addEventListener('unhandledrejection', (event) => problems.push(String(event.reason)))
  const pulse = setInterval(() => put(`${label}-now.json`, JSON.stringify({
    seconds: seconds(), status: document.querySelector('#status span')?.textContent, problems, visible: document.visibilityState,
  })), 2000)
  try {
    for (const id of ['language', 'model']) {
      const value = params.get(id)
      if (value) (document.getElementById(id) as HTMLSelectElement).value = value
    }
    const blob = await (await fetch(`/__selftest/${source}`)).blob()
    let clock = performance.now()
    const lap = () => Math.round(-clock + (clock = performance.now()))
    const media = await openVideo(new File([blob], source))
    if (!media) throw new Error(errorText())
    Object.assign(report, { openMs: lap(), width: media.width, height: media.height, duration: media.duration, hdr: media.hdr })

    const preset = params.get('preset')
    if (preset) engine.applyPreset(undefined, Number(preset))
    const speech = await transcribe()
    if (!speech) throw new Error(errorText())
    Object.assign(report, {
      language: speech.language, loadMs: Math.round(speech.loadTime), speechMs: Math.round(speech.speechTime),
      text: speech.words.map((word) => word.text.trim()).join(' '), words: speech.words,
    })
    await put(`${label}.srt`, engine.srt())

    if (params.get('export') !== 'no') {
      lap()
      const file = { ...await temporaryFile('selftest.mp4'), finish: async () => {} }
      if (!(await makeVideo(file))) throw new Error(errorText())
      const result = await file.read()
      Object.assign(report, { exportMs: lap(), exportBytes: result.size, output: await describe(result) })
      await put(`${label}.mp4`, result)
    }
    report.ok = true
  } catch (error) {
    report.error = String(error)
  }
  clearInterval(pulse)
  await put(`${label}.json`, JSON.stringify(report, null, 1))
  document.title = report.ok ? 'selftest ok' : 'selftest failed'
}

const describe = (file: Blob) => withInput(file, async (input) => {
  const video = (await input.getPrimaryVideoTrack())!
  const audio = await input.getPrimaryAudioTrack()
  let frames = 0
  for await (const _ of new CanvasSink(video, { width: 64 }).canvases()) frames++
  return {
    frames, width: await video.getDisplayWidth(), height: await video.getDisplayHeight(),
    duration: await input.computeDuration(), audio: audio ? await audio.getCodec() : null,
  }
})

/** /?selftest=x.mp4&storage writes and reads back a file as large as the biggest part of the model. */
async function checkStorage() {
  const report: Record<string, unknown> = {}
  const root = await navigator.storage.getDirectory()
  try {
    const files: string[] = []
    for await (const [name, handle] of await root.getDirectoryHandle('models')) {
      files.push(`${name.split('%2F').pop()} ${(await (handle as FileSystemFileHandle).getFile()).size}`)
    }
    report.files = files
  } catch (error) {
    report.files = String(error)
  }
  for (const size of [1000, 380_000_000]) {
    try {
      await modelCache.put('test', new Response(new Uint8Array(size).fill(7)))
      const read = await (await modelCache.match('test'))!.arrayBuffer()
      report[size] = read.byteLength === size && new Uint8Array(read)[size - 1] === 7
    } catch (error) {
      report[size] = String(error)
    }
  }
  report.estimate = await navigator.storage.estimate()
  await (await root.getDirectoryHandle('models')).removeEntry('test').catch(() => {})
  return report
}
