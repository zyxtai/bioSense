# BioSense optimization and redesign

Baseline is BioSense commit `79bc37a`. The design and asset reference is Praya Touch commit `609512c8e2c7904ee35ca23cc855f09dc5d1e28c`. The audit covered the Rust port, the reference HTML and production CSS, the model catalog, PWA files, and asset inventory.

## Repository audit

| Surface | Finding and change |
| --- | --- |
| Startup and model loading | The default Animal cell contains 1,000,277 vertices in a 10.18 MiB GLB. The old viewer downloaded and decoded it on the UI thread, then uploaded it before drawing. The new dedicated worker performs Rust parsing, Draco or Meshopt decoding, texture decoding and normalization. It transfers typed arrays to the main thread for direct WebGL upload. Navigating away aborts the in-flight load. A thumbnail shows while loading. The worker closes once it has delivered its buffers and finished any cache write. |
| WebGL | The one-pixel picking pass previously stalled the UI while it read pixels back synchronously. Hover now reads through a pixel-pack buffer and polls a GPU fence. Explicit pointer or keyboard selection retains immediate picking. Rendering updates within one animation frame, camera matrices are reused, and compatible adjacent procedural meshes batch without reordering triangles or changing part anchors. The main scene handles context loss and restoration. |
| Input | The MediaPipe bridge reuses one landmark buffer, uses video-frame callbacks with a requestAnimationFrame fallback, and stops the stream and tracker on disable or page exit. Rust reads up to two hands without allocating a per-frame hand list. Gesture thresholds, smoothing, and release damping are unchanged. The auto-rotation timer exists only while that control is enabled. |
| Catalog and interface | Catalog cards and thumbnails are deferred until the library opens. Search names are indexed once and cards are appended as a document fragment. The preview shows details, facts, and exploration progress for the focused card. DOM references are cached by ID. Rust modules separate loading, rendering, input, library, and authoring from shared application state. |
| Sound and authoring | Exploration tones reuse the gain and stereo-pan nodes. Leaving contact cancels the active cue. The original recordings, narration and vibration still use the browser's existing APIs. The authoring panel has separate text and photo modes. Rust photo decoding and resampling run in the worker and the file stays local. The existing local project schema and Ollama configuration are preserved. |
| Offline and versioning | The service worker installs a small versioned shell. Camera files, models and source media are excluded from that initial download. The first model is saved from its existing response. Up to 12 recent models are cached separately from the complete, resumable pack. Prior downloaded files retain their revision-keyed cache. The old shell's bundled model and camera files migrate to that pack. Installation refreshes stable shell URLs so that a new worker cannot inherit stale HTML from the HTTP cache. Rust retains byte-range handling for cached audio and serves the network response when an optional cache write fails. |
| Source assets | All 670 imported files hash-match the pinned reference. All 135 GLBs retain their input geometry, textures and materials. The original application bundle and original stylesheet are excluded from execution. References, original metadata, credits, and import paths are preserved. |

## Design

The canvas occupies the viewport with a charcoal radial field, scientific orbit guides, and orange contact and selection cues. BioSense keeps the model visible while a floating dock provides library access, navigation, progress and exploration modes. The library uses a search-and-filter grid, original thumbnails, and a contextual preview. Parts, Braille, ASL, and the wearable simulation have dedicated contextual surfaces. The Make workspace keeps the project controls close to the input and result. Light and high-contrast palettes share the same semantic tokens. Reduced-motion settings remove interface transitions, and the mobile layout keeps the same controls in two dock rows.

The five local typefaces are Inter, Atkinson Hyperlegible Next, Atkinson Hyperlegible Mono, Barlow Condensed, and Noto Sans Devanagari. The font directory includes their SIL Open Font Licenses. The layout and CSS were implemented independently of the reference stylesheet.

| View | Before | After |
| --- | --- | --- |
| Desktop, 1440 × 900 | [Original BioSense desktop](before-desktop.jpg) | [Redesigned desktop](after-desktop.jpg) |
| Mobile, 390 × 844 | [Original BioSense mobile](before-mobile.jpg) | [Redesigned mobile](after-mobile.jpg) |
| Model library | Embedded in the desktop workspace | [Searchable overlay and preview](after-library.jpg) |

## Reproducing the benchmarks

Build and serve the archived baseline and the branch in separate directories. The default model and all imported assets must come from the same pinned revision. Serve each build at a separate origin for cold trials. Run Chrome from a dedicated test profile with WebGL 2 and a local DevTools port. The automated comparison below uses SwiftShader to make the baseline and candidate use the same renderer.

```sh
/path/to/chrome --headless --remote-debugging-port=9368 \
  --user-data-dir=/tmp/biosense-benchmark-chrome \
  --use-angle=swiftshader --enable-unsafe-swiftshader \
  --disable-background-timer-throttling --disable-renderer-backgrounding about:blank
node docs/performance/benchmark.mjs http://127.0.0.1:4173/ http://127.0.0.1:4184/ 3
```

The script runs in Node.js 22 or newer. It opens isolated browser contexts and reports the first WebGL draw submission, main-thread long tasks, time spent issuing synchronous WebGL uploads, request-animation-frame intervals, WebGL readback calls, source-model switches, and search event time. A GPU readback call duration is distinct from end-to-end hover latency. Main-thread WASM memory is the exported linear heap around the first draw and after four switches. It excludes worker memory during decoding, JS buffers, textures and browser process memory. The 400 ms idle check counts WebGL draw calls. It cannot quantify power use. The larger full-screen canvas also changes the GPU workload from the baseline.

## Measurements

Three isolated localhost trials in Chromium at 1440 × 900. Time values below are medians across trials. Frame and readback percentiles are calculated within each trial first.

| Metric | Baseline | Redesigned |
| --- | ---: | ---: |
| Eager offline shell, file bytes | 41,831,635 | 3,720,188 |
| WASM, file bytes | 3,123,442 | 3,249,708 |
| WASM, gzip level 9 bytes | 846,139 | 873,619 |
| First 3D draw submitted | 896.9 ms | 993.9 ms |
| Longest main-thread startup task | 780 ms | 138 ms |
| Main-thread WASM heap after first draw | 308.7 MiB | 2.5 MiB |
| Main-thread WASM heap after four switches | 308.7 MiB | 2.5 MiB |
| WebGL upload calls, synchronous time | 23.4 ms | 27.7 ms |
| Hover frame interval, p50 / p95 | 33.3 / 433.4 ms | 33.3 / 33.4 ms |
| Hover GPU readback call, p95 | 477.7 ms | 0.2 ms |
| Idle draw calls over 400 ms | 0 | 0 |
| Library filtering event | 0.3 ms | 0.2 ms |
| Switch to Heart after Animal cell | 50.6 ms | 70.6 ms |
| Switch to Brain after Heart | 422.5 ms | 68.0 ms |
| Switch to DNA double helix after Heart | 542.7 ms | 572.1 ms |

The eager offline shell shrank by 91.1%. The full original assets still total about 156 MiB. The isolated software renderer made baseline readback stalls especially visible. These frame and readback numbers describe that fixture. The first draw took about 97 ms longer on localhost, where the worker must initialize and transfer geometry and the original GLB downloads quickly. The longest UI-thread startup task fell 82%. The early-start worker's median first draw was 18 ms earlier than starting the worker after WASM initialization in a separate paired comparison.

With the synthetic Chromium webcam, the production MediaPipe runtime averaged about 20 inferences per second over an 800 ms sample. The median inference call was 17.4 ms. A one-off localhost pack run saved all 665 on-demand files in 359 ms. That result measures loopback behavior and disk caching, and does not estimate transfer time on Vercel.

### Release variants

| Profile experiment | WASM bytes | Gzip bytes | Median first draw |
| --- | ---: | ---: | ---: |
| Full LTO, Rust optimization level 3 | 3,242,888 | 873,567 | 924 ms |
| Rust optimization level `s`, preserve target features | 3,311,038 | 814,273 | 1,057 ms |
| Binaryen 123 `wasm-opt -O2` after bindgen | 2,475,639 | 803,185 | 1,027 ms |
| Thin LTO and four codegen units | 3,196,783 | 874,589 | — |

These experiments preceded the early default-model startup change and used the same source within the comparison. Stripping all symbols produced a smaller file but removed the `target_features` section and made wasm-bindgen warn about target feature detection. Thin LTO was measured for size. Full LTO and level 3 had the shortest median first draw among the tested profiles and remain the release configuration.

The [timing samples](chromium-timings.json) include the per-trial timing and memory diagnostic values.

## Validation

- Rust formatting, four unit tests, strict WASM Clippy, and the locked Trunk release build passed.
- Chromium exercised the 149-entry library, original models, procedural scenes, plate views, settings, both languages, ASL, Braille, keyboard and touch input, model making, STL export, and local persistence. Browser tests used synthetic landmarks and a fake webcam for pinch rotation, two-hand zoom, and track shutdown. The real MediaPipe runtime ran on the fake video stream.
- The production worker decoded the 132 original exploration GLBs and all three rig GLBs. Its sequential localhost diagnostic took 519 ms for Animal cell and 526 ms for White blood cell, including fetch, WASM initialization, decode, and creation of transferable buffers.
- The offline test populated all 665 pack entries, then reloaded offline and opened an unused Neuron GLB and Number line plate. The cached cow recording served HTTP 206 for bytes 10–24 and returned 416 for an out-of-range request. All three manifest icons were available offline.
- An online service-worker migration from the baseline preserved exploration progress, the source model and camera asset, and a cached recording. The test then made the server unavailable and reloaded the redesigned app with the updated shell.
- Chromium selected the nucleus through asynchronous pointer picking and restored a deliberately lost WebGL context. Instrumented audio calls confirmed a tone, a stereo panner, the source cow recording, and a vibration pattern. A mocked local Ollama server exercised discovery and model generation.
- Safari loaded the catalog, switched to Plant cell, and selected the nucleus. The Animal cell framebuffer diagnostic returned a nontransparent rendered pixel and WebGL error code 0. Automated Safari WebDriver was disabled on the test machine.
- [Regression checklist and remaining differences](../../PARITY.md)

## Limits and recommendations

The original 10.18 MiB Animal cell remains the biggest dependency in a cold visit. The browser can stay responsive during decoding, but full-detail 3D still needs all of that model. A Vercel preview measured with a real mobile connection is the appropriate next comparison for network-bound startup. This audit did not measure total process memory, battery usage, device-level GPU counters, real-hand motion-to-photon latency, or physical vibration. A supported device and installed English or Hindi voices determine the actual hardware and speech behavior.

## Modified files

- **Workspace and design** · `index.html`, `web/style.css`, `web/manifest.webmanifest`, and the fonts and licenses in `web/fonts/`.
- **Rust application** · `Cargo.toml`, `src/lib.rs`, `src/app.rs`, all five modules in `src/app/`, `src/catalog.rs`, `src/feedback.rs`, `src/hand.rs`, `src/model.rs`, `src/model_worker.rs`, `src/offline.rs`, and `src/scene.rs`.
- **Browser and build boundaries** · `web/decode-client.js`, `web/model-worker.js`, `web/hand-tracking.js`, `web/sw.js`, and `scripts/prepare-offline`.
- **Verification** · `README.md`, `PARITY.md`, and the report, benchmark script, measurements, and screenshots in `docs/performance/`.
