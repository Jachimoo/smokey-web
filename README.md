<p align="center"><img src="web/public/icon.png" width="120" alt="smokey icon"></p>

# smokey for every computer

Adds captions to videos: in a browser, on a Mac and on Linux. The video never leaves the computer. Speech recognition, the preview and the export all run locally, and the network is used only to download the speech model, once.

This is a second version of [smokey for the Mac](https://github.com/Jachimoo/smokey), with a core in Rust shared by all three platforms. Projects saved by the Mac app open here too.

- captions with word timing in Polish, English, German, French, Spanish and other languages written in Latin or Cyrillic
- 14 styles, for the whole video or for one caption, and highlighting of the current word or of chosen words
- dragging and rotating captions on the video
- a timeline for typing, cutting, joining and moving captions and single words
- export to MP4 and SRT, and projects that can be opened again
- the interface in English, Polish, German, French and Spanish

## In a browser

You need Rust (with `rustup`), Node.js and a browser with WebGPU.

```bash
cd web
npm install
npm run dev
```

Then open http://localhost:5188. The first start also installs the WebAssembly tools, which takes about a minute.

## As an app

```bash
cd web
npm install
npm run app
```

The result is in `target/release/bundle`: `smokey.app` for macOS 26 or newer, a `.deb` package on Linux. An app is built on the system it is for, also for the same kind of processor. On Linux the build needs these packages (names from Ubuntu 24.04):

```bash
sudo apt install build-essential cmake clang libclang-dev pkg-config libssl-dev libwebkit2gtk-4.1-dev librsvg2-dev patchelf
```

The Mac app is not signed with a developer certificate, so on another Mac the system will block it at first.

## Shortcuts

| Key | What it does |
|---|---|
| Space | play or pause |
| ← → | previous or next frame |
| ↑ ↓ | previous or next caption |
| Enter | edit the text |
| B | cut at the playhead |
| N | add a caption |
| J | join with the next one |
| [ ] | start or end the caption here |
| Backspace | delete |
| + − 0 | zoom of the video |
| ⌘Z, ⇧⌘Z | undo, redo |
| ⌘O, ⌘S, ⌘E, ⇧⌘E | open, save the project, export MP4, export SRT |

On Linux use Ctrl in place of ⌘.

## How it is built

| Part | What it does |
|---|---|
| `crates/core` | Rust, no platform code: splitting words into captions, editing, undo, projects, SRT, drawing captions |
| `crates/wasm` | A thin layer that exposes the core to JavaScript |
| `crates/speech` | Whisper on the processor, with whisper.cpp. Used only on Linux, whose web view has no WebGPU |
| `web` | The interface, Whisper on the GPU with transformers.js, reading and writing video with Mediabunny and WebCodecs |
| `desktop` | The window for macOS and Linux, with Tauri: files, menus, the native speech recognition |

The preview and the export draw captions with the same Rust code, so they look the same.

## Tests

```bash
cargo test
cargo test -p smokey
cd web && npm run check
```

One of the tests checks that the core splits a transcript exactly like the Swift app, and another opens a project saved by it.

The whole path can be tested in any browser. Put a video in `web/.selftest`, start the dev server and open `http://localhost:5188/?selftest=video.mp4&language=pl`. The exported video, the captions and a report with times land in `web/.selftest/out`. The desktop app does the same when built with the feature `selftest`; see `web/src/selftest.ts`.

## Limits

- HDR videos are exported in standard range
- speech recognition on Linux runs on the processor, so it is slower than on a graphics card
- there is no Windows app

## License

The code is under the [MIT License](LICENSE). The fonts in `web/public/fonts` are under the SIL Open Font License; the licenses are next to them.
