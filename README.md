# bioSense

A Rust/WebAssembly port of Praya Touch for exploring cells, organs, instruments, diagrams, and science models. Rust handles the interface, interaction, 3D decoding and rendering, feedback, authoring, and offline cache policy. The port uses three-d over WebGL 2, native Rust Draco and Meshopt decoders, and the original MediaPipe runtime.

## Run locally

Install stable Rust, Python 3, and [Trunk](https://trunk-rs.github.io/trunk/). Run these commands from this directory.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
./scripts/import-assets
trunk serve --release --port 4173
```

Open [http://127.0.0.1:4173/](http://127.0.0.1:4173/). Pass the pinned upstream checkout to `./scripts/import-assets` to reuse an existing copy. Use `trunk build --release` for a static deployment from `dist/`. Serve over HTTPS or localhost for camera access and the service worker.

## Explore

- The library includes 132 original exploration GLBs, seven Rust-generated science scenes, and ten interactive tactile reliefs. It also includes the original three glove and hand GLBs in **Wear**. Browse original thumbnails or open a subject's **Cutout view**.
- Drag the model with mouse or touch. Use the arrow keys to move the fingertip and brackets to cycle through parts. **Hand** uses webcam landmarks. Pinch and move to rotate. Move two pinched hands apart or together to zoom.
- **Feel** enables stereo cues, source recordings on applicable models, and vibration where supported. **Read outline** and Enter use the browser's available English and Hindi voices. The Braille and ASL panels represent the English spelling. **Wear** shows which simulated glove actuator is active. It uses the same touch feedback as the viewer.
- Tactile plates have a 3D relief, a flat view, and a millimeter-scale STL export. **Make** builds editable geometry from a shape description or an uploaded photograph. It saves projects in browser storage and exports STL models. A photograph creates a colored relief. For open-ended text prompts, enable the local Ollama option with an installed model and access from the site's origin.
- **Download assets** in **Settings** saves the complete library for offline use. The app separately saves its shell and recently opened 3D models. Camera assets download when tracking starts or as part of the complete offline pack. Browser storage quotas and site-data settings govern availability.

[Feature checklist and verification](PARITY.md) · [Performance audit and screenshots](docs/performance/PERFORMANCE.md)

## Asset credits

The import pins [Praya Touch at `609512c`](https://github.com/prathamjain3d-beep/praya-touch/tree/609512c8e2c7904ee35ca23cc855f09dc5d1e28c). The original asset files are kept unchanged in the local, Git-ignored `upstream/` folder. BioSense executes the bundled MediaPipe runtime and renders the interface with its own stylesheet and Rust controls.

The source credits [thebuggeddev/anatomy](https://github.com/thebuggeddev/anatomy) for organ models and structure positions, GoldenSun/LearningCell for model assets, [vinish.dev](https://vinish.dev/free-3d-models) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) for its model series, the Praya Tactile Engine for plates, and wpclipart.com via Wikimedia Commons for ASL letter pictures.
