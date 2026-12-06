# Praya Touch parity checklist

The reference build uses upstream revision `609512c8e2c7904ee35ca23cc855f09dc5d1e28c`. Its published HTML points to the same hashed production bundle as the pinned checkout. The audit uses the live page, HTML, CSS, production bundle, service worker, manifest, and local asset inventory.

| Reference surface | Rust implementation | Acceptance check |
| --- | --- | --- |
| Start screen and familiar navigation. Previous/next model, library button with thumbnail and progress, Feel, Hand, Info, Wear, Make, audio, language, keyboard guide, rotate, reset, describe | `app.rs`, `index.html`, `web/style.css` | Find each action with a keyboard and at desktop and narrow widths. Exercise it from the live build. |
| Library search, category filtering, active item, original thumbnail and cutout, English/Hindi names, information and facts, per-model exploration progress | `catalog.rs`, `app.rs` | Filter, navigate, reload, and compare the selected entries and localized content. |
| Webcam feed, full 21-point skeleton, fingertip cursor, tracking status, camera help, hand overlay, adjustable view | `hand.rs`, `app.rs`, `web/hand-tracking.js` | Start and stop a camera stream and feed recorded or synthetic landmarks through the browser rendering path. |
| Pinch-to-rotate, normalized thresholds and hysteresis, smoothed changes, release damping, loss-of-hand cleanup, camera zoom and other gestures | `hand.rs`, `app.rs`, `scene.rs` | Assert that the camera moves only after grabbing, continues while held between thresholds, and comes to rest after release. |
| Model loader, source Draco and Meshopt GLBs, original model views and organ landmarks, picking and selection, procedural science models, lens, and camera resets | `model.rs`, `scene.rs`, `procedural.rs` | Decode all imported GLBs, navigate across categories, pick mapped parts, and rotate the procedural scenes. |
| Touch cues, positional pitch and pan, original samples, animal and machine sounds, vibration, live part readout and tracking trails | `feedback.rs`, `catalog.rs`, `app.rs` | Pick parts at different positions, inspect audio scheduling and original sample requests, and verify vibration patterns on a supported device or instrumented browser. |
| English and Hindi spoken descriptions, outlines, information, Braille and ASL selection from the source imagery | `catalog.rs`, `feedback.rs`, `app.rs` | Inspect utterance text/language, Braille, signs and information with both language choices. |
| Simulated wearable readout, glove fingers and palm, pulse pattern, spatial audio and Braille | `app.rs`, `feedback.rs`, `scene.rs` | Open Wear mode, select parts, and confirm the contacting fingers and output update. |
| Tactile plates and labels, original cutouts, diagram exploration and print access | `app.rs`, `catalog.rs`, `model.rs` | Open all plate diagrams, select their labeled regions, and open the printable view. |
| Model appearance, theme and contrast, text size, hand display, touch trails, signs, pointer/touch/keyboard alternatives | `app.rs`, `scene.rs`, `web/style.css` | Exercise each setting, check keyboard paths, and verify the interface at desktop and mobile widths. |
| Local model authoring by description or photograph, part naming, reopen and export | `maker.rs`, `app.rs` | Create a model from each input, name its parts, reload, reopen, and export it. |
| Static PWA, install metadata and icons, offline model/diagram/audio access, update lifecycle | `offline.rs`, `scripts/prepare-offline`, `web/sw.js`, `web/manifest.webmanifest` | Download the full pack, disable networking, reload, and open previously unused assets. |
| Byte-preserving asset import and credits | `scripts/import-assets`, `README.md` | Compare all imported files with the source checkout. Keep the anatomy and model-series attribution. |

## Upstream asset inventory

- `assets/` contains three JavaScript bundles and the compiled reference stylesheet. Only the unchanged MediaPipe runtime is loaded by the Rust port. The reference application, worker and stylesheet are retained in the local import for audit.
- `cutouts/` and `thumbs/` each contain 149 images. `models/` contains 135 GLBs, including the three hand/glove rigs. `plates/` contains ten plate records and the position map.
- `draco/` contains the decoder JavaScript, WebAssembly and wrapper. `mediapipe/` contains the hand-landmark model and SIMD/non-SIMD runtimes.
- `signs/asl/` contains 26 ASL letter images. `sounds/` contains 182 recordings and a sample index.
- Root assets include the original favicon, Apple touch icon and three PWA icons. The reference service worker caches the app shell and used models. The requested offline pack also covers models, sounds, diagrams and thumbnails that the user has never opened.

Pixel-level reproduction of the original interface requires permission to reproduce the design. The port retains the requested controls and navigation in a visually distinct layout.

## Redesign verification

The optimization branch preserves the existing Rust feature set. The full audit, measurements and screenshots are in the [performance report](docs/performance/PERFORMANCE.md).

| Area | Verification on the redesigned build |
| --- | --- |
| Navigation and library | Chromium opened all 149 entries in the overlay, filtered by name and category, and exercised previous and next, the keyboard guide, zoom, auto-rotate, Info, and the dock. The viewport was checked at 1440 px and 390 px. |
| Models and selection | The Rust worker decoded every original exploration GLB and all three hand rigs. Chromium opened all seven generated science models, exercised keyboard and framebuffer pointer selection, and restored a deliberately lost WebGL context. Safari rendered nontransparent WebGL pixels, advanced to Plant cell, and selected its nucleus. |
| Camera and gestures | Chromium started the original MediaPipe runtime with a synthetic webcam and consumed deterministic landmark sequences for pinch rotation, two-hand zoom, and loss of tracking. It released the fake webcam track on disable. The Rust gesture tests cover hysteresis and release damping. |
| Sensory and language output | Chromium checked English and Hindi utterance requests, Braille, source ASL letters, settings, the simulated index actuator, synthetic vibration calls, a tone, and the original cow recording request. Actual speech and device vibration depend on the device. |
| Plates and print | Chromium opened all ten tactile plates, checked an original cutout and the optics panel, switched to a flat plate diagram, and exported STL. |
| Authoring | Chromium created text and photograph projects, renamed and persisted a part, reopened the text model, and invoked STL export. A mocked local Ollama endpoint verified model discovery and generation. |
| Offline and assets | Chromium populated all 665 on-demand cache entries, reloaded offline, opened an unused model and plate, and checked cached audio byte ranges and manifest icons. A baseline-to-redesign worker upgrade retained progress, camera assets, and already downloaded files through an offline reload. All 670 imported files matched the pinned checkout byte for byte. |
| Build | Rust formatting, four Rust tests, strict WASM Clippy, and the locked production Trunk build passed. |

## Remaining differences

The redesign independently implements the reference’s canvas-first interaction and charcoal-and-orange palette. The generated science and lens scenes use Rust implementations with their own visual details. The full upstream AR gesture set, animated animal and machine simulations, ISL mode, and Codex/Hunyuan3D authoring backends remain outside this build.

Camera input requires permission and a secure context. A physical phone or wearable vibration test requires suitable hardware. Browsers only expose device vibration on supported platforms and use the voices installed in the browser or operating system. The glove, bone-conduction and Braille readouts are on-screen simulations. Physical wearables would require a device and its communication protocol.
