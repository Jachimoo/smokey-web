<p align="center"><img src="web/public/icon.png" width="120" alt="smokey icon"></p>

# smokey for the browser (prototype)

Adds captions to videos in the browser. The video never leaves the computer: speech recognition, the preview and the export all run locally. The network is used only to download the speech model, once.

This is a prototype that answers one question: is the quality and speed good enough to build one version of [smokey](https://github.com/Jachimoo/smokey) for the web, macOS and Linux?

## Running it

You need Rust (with `rustup`), Node.js and a browser with WebGPU.

```bash
cd web
npm install
npm run dev
```

Then open http://localhost:5188. The first start also installs the WebAssembly tools, which takes about a minute.

1. Drop an MP4 or MOV file on the page.
2. Choose the spoken language and click **Transcribe**.
3. Double-click a caption to edit it, or drag its edges to change its length. Space plays, Backspace deletes, ⌘Z undoes.
4. Save an MP4 with captions or an SRT file.

## How it is built

| Part | What it does |
|---|---|
| `crates/core` | Rust, no browser code: splitting words into captions, editing, SRT, cutting audio at pauses, drawing captions |
| `crates/wasm` | A thin layer that exposes the core to JavaScript |
| `web/src/speech.worker.ts` | Whisper on the GPU, with transformers.js |
| `web/src/media.ts` | Reading and writing video, with Mediabunny and WebCodecs |
| `web/src/timeline.ts`, `main.ts` | The interface |

The preview and the export draw captions with the same Rust code, so they look the same.

## Tests

```bash
cargo test
```

One of the tests checks that the Rust core splits a transcript exactly like the Swift app.

The whole path can be tested in any browser. Put a video in `web/.selftest`, start the dev server and open `http://localhost:5188/?selftest=video.mp4&language=pl`. The exported video, the captions and a report with times land in `web/.selftest/out`.

## What is missing

- one style (Lantern); no moving or rotating captions, no highlight settings
- HDR videos are exported in standard range
- the exported file is built in memory, so very long videos may not fit
- captions work in languages written in Latin and Cyrillic; emoji are skipped
- no saving of projects
- macOS and Linux apps

The caption font is [Nunito Sans](web/public/NunitoSans-LICENSE.txt), under the SIL Open Font License.
