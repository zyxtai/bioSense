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

## Verification report

| Area | Result |
| --- | --- |
| Start and navigation | The release exposes start exploration, previous/next, library, Feel, Hand, Info, Wear, Make, settings, keyboard guide, rotate, reset, and outline. The navigation follows the reference feature set in a distinct design. |
| Library and bilingual content | Chrome displayed 149 reference entries, filtered the library, switched English/Hindi, updated exploration progress, and displayed the original descriptions and facts. |
| Hand tracking | Chrome initialized the original MediaPipe runtime, consumed synthetic webcam video and 21-landmark packets, and released the video track on stop. |
| Pinch gestures | Browser marker positions confirmed that pointing leaves the view steady, a pinch rotates the view between the two thresholds, and release settles. Rust tests also cover two-hand zoom and reacquisition. |
| Models and selection | The Rust decoder validated all 135 original GLBs. Chrome exercised direct picking, textured-cell highlighting, and organ markers and opened all seven procedural scenes. The procedural geometry, material treatment, and optics are Rust reimplementations with different visual details. |
| Multi-sensory output | Chrome exercised source audio retrieval, spatial audio scheduling, vibration invocation, the Braille label, the original ASL letter assets, and Hindi speech synthesis. The test intercepted physical output calls. |
| Wearables | The viewer loads the original glove or either original hand mesh and marks the active virtual finger. Chrome verified loading the glove and updating the index actuator. |
| Plates and cutouts | Chrome opened all ten tactile plates as 3D views with the original height and label maps. It checked the flat view, an original cutout, and a binary STL export. |
| View and fallback controls | Chrome exercised the pointer, keyboard cycling, reset, auto-rotation, contrast, and X-ray options. Layout checks covered a 390 px phone viewport and 1440 px desktop viewport. Camera control remains opt-in. |
| Model authoring | Chrome built a model from a text description, renamed and persisted a part, reopened it, and exported a valid STL. It also created and saved a photograph-based relief. Open-ended text uses a configured local Ollama instance. A mocked response verified the request and generated project workflow. Photograph input uses a Rust relief model in place of the upstream Hunyuan3D service. |
| Offline and installation metadata | Chrome downloaded the complete pack. With the test server stopped, the app reloaded, reopened a saved model, opened an unused GLB, fetched plate data, served a 206 audio response, and loaded all three manifest icons. |
| Asset import | The 670 requested source assets match the pinned checkout byte for byte. Cargo tests, strict WASM Clippy, and the production Trunk build passed. |

## Remaining differences

Pixel-level matching requires permission to reproduce the reference design. The port uses a distinct interface and Rust reimplementations of the generated science and lens scenes. The full upstream AR gesture set, animated animal and machine simulations, ISL mode, and Codex/Hunyuan3D authoring backends remain outside this build.

Camera input requires permission and a secure context. A physical phone or wearable vibration test requires suitable hardware. Browsers only expose device vibration on supported platforms and use the voices installed in the browser or operating system. The glove, bone-conduction and Braille readouts are on-screen simulations. Physical wearables would require a device and its communication protocol.
