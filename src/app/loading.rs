use super::*;

pub(super) fn open_entry(shared: &Shared, index: usize) {
    let (request, path, entry_id, window, signal) = {
        let mut app = shared.borrow_mut();
        if let Some(previous) = app.pending.take() {
            previous.abort();
        }
        app.pending = AbortController::new().ok();
        app.request += 1;
        app.entry = index;
        app.hand.reset();
        app.trail.clear();
        app.draw_trail();
        app.visited = app
            .preference(&format!("progress-{}", app.current().id))
            .unwrap_or_default()
            .split(',')
            .filter_map(|part| part.parse::<usize>().ok())
            .filter(|index| *index < app.current().parts.len())
            .collect();
        app.part = None;
        app.loaded = false;
        app.failed = false;
        app.diagram_ratio = None;
        app.plate_art = None;
        app.plate_flat = false;
        app.cutout = false;
        app.show_cursor = false;
        let window = app.window.clone();
        app.feedback.stop(&window);
        if let Some(scene) = &mut app.scene {
            scene.clear();
        }
        app.hidden("plate", true);
        app.hidden("canvas", false);
        app.element("plate").remove_attribute("src").ok();
        app.render_entry();
        app.render_info();
        app.render_parts();
        app.render_readout();
        app.refresh_scene();
        let path = app.current().path.clone();
        let entry_id = app.current().id.clone();
        let signal = app.pending.as_ref().map(AbortController::signal);
        (app.request, path, entry_id, window, signal)
    };
    let shared = shared.clone();
    spawn_local(async move {
        let result = if path.starts_with("made:") {
            Ok(Loaded::Made)
        } else if path.ends_with(".webp") {
            Ok(Loaded::Procedural)
        } else if path.ends_with(".json") {
            load_plate(&window, &path, signal.as_ref())
                .await
                .map(Loaded::Diagram)
        } else if shared.borrow().scene.is_none() {
            Err("WebGL 2 is unavailable".into())
        } else {
            load_model(&window, &path, &entry_id, signal.as_ref()).await
        };
        let main_thread_glb = matches!(result, Ok(Loaded::Glb(_)));
        let mut app = shared.borrow_mut();
        if app.request != request {
            return;
        }
        app.pending = None;
        let loaded = match result {
            Ok(Loaded::Made) => {
                let App {
                    scene,
                    entries,
                    entry,
                    projects,
                    ..
                } = &mut *app;
                let item = &entries[*entry];
                projects
                    .iter()
                    .find(|project| project.id == item.id)
                    .ok_or_else(|| JsValue::from_str("Model project is unavailable"))
                    .and_then(|project| project.model(item).map_err(JsValue::from))
                    .and_then(|model| {
                        scene
                            .as_mut()
                            .ok_or_else(|| JsValue::from_str("WebGL 2 is unavailable"))?
                            .load(model, &item.view)
                            .map_err(JsValue::from)
                    })
            }
            Ok(Loaded::Procedural) => {
                let App {
                    scene,
                    entries,
                    entry,
                    ..
                } = &mut *app;
                let item = &entries[*entry];
                scene
                    .as_mut()
                    .ok_or_else(|| "WebGL 2 is unavailable".into())
                    .and_then(|scene| {
                        procedural::build(item)
                            .and_then(|model| scene.load(model, &item.view))
                            .map_err(JsValue::from)
                    })
            }
            Ok(Loaded::Diagram(plate)) => {
                let loaded = plate
                    .build(&app.window, app.current())
                    .map_err(JsValue::from);
                loaded.and_then(|plate| {
                    app.diagram_ratio = Some(plate.ratio);
                    app.plate_art = Some((plate.flat, plate.stl));
                    let App {
                        scene,
                        entries,
                        entry,
                        ..
                    } = &mut *app;
                    scene
                        .as_mut()
                        .ok_or_else(|| JsValue::from_str("WebGL 2 is unavailable"))?
                        .load(plate.model, &entries[*entry].view)
                        .map_err(JsValue::from)
                })
            }
            Ok(Loaded::Decoded(model)) => {
                let App {
                    scene,
                    entries,
                    entry,
                    ..
                } = &mut *app;
                scene
                    .as_mut()
                    .ok_or_else(|| "WebGL 2 is unavailable".into())
                    .and_then(|scene| scene.load_decoded(model, &entries[*entry].view))
                    .map_err(JsValue::from)
            }
            Ok(Loaded::Glb(bytes)) => {
                let App {
                    scene,
                    entries,
                    entry,
                    ..
                } = &mut *app;
                let item = &entries[*entry];
                Model::load(&bytes, item)
                    .and_then(|model| scene.as_mut().unwrap().load(model, &item.view))
                    .map_err(JsValue::from)
            }
            Err(error) => Err(error),
        };
        app.loaded = true;
        if let Err(error) = loaded {
            app.failed = true;
            app.attr("plate", "src", &asset(&app.current().thumb));
            app.hidden("plate", false);
            web_sys::console::error_1(&error);
        }
        app.render_entry();
        app.refresh_scene();
        if !app.offline_started {
            app.offline_started = true;
            let first = (!app.failed && main_thread_glb).then(|| asset(&path));
            offline::register(&app.window, first);
        }
    });
}

enum Loaded {
    Glb(Vec<u8>),
    Decoded(DecodedModel),
    Made,
    Diagram(Plate),
    Procedural,
}

async fn load_model(
    window: &Window,
    path: &str,
    entry_id: &str,
    signal: Option<&AbortSignal>,
) -> Result<Loaded, JsValue> {
    if let Some(signal) = signal {
        let decoded = JsFuture::from(model_worker::decode_model(&asset(path), entry_id, signal))
            .await
            .and_then(DecodedModel::from_packet);
        match decoded {
            Ok(model) => return Ok(Loaded::Decoded(model)),
            Err(error) if signal.aborted() => return Err(error),
            Err(error) => web_sys::console::warn_2(
                &"Worker decode fell back to the main thread".into(),
                &error,
            ),
        }
    }
    load_bytes(window, path, signal).await.map(Loaded::Glb)
}

async fn response(
    window: &Window,
    path: &str,
    signal: Option<&AbortSignal>,
) -> Result<Response, JsValue> {
    let options = web_sys::RequestInit::new();
    options.set_signal(signal);
    let response = JsFuture::from(window.fetch_with_str_and_init(&asset(path), &options))
        .await?
        .dyn_into::<Response>()?;
    if !response.ok() {
        return Err(format!("Could not retrieve {path} (HTTP {})", response.status()).into());
    }
    Ok(response)
}

async fn load_bytes(
    window: &Window,
    path: &str,
    signal: Option<&AbortSignal>,
) -> Result<Vec<u8>, JsValue> {
    let buffer = JsFuture::from(response(window, path, signal).await?.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

async fn load_plate(
    window: &Window,
    path: &str,
    signal: Option<&AbortSignal>,
) -> Result<Plate, JsValue> {
    let json = JsFuture::from(response(window, path, signal).await?.text()?)
        .await?
        .as_string()
        .ok_or("Missing diagram data")?;
    serde_json::from_str(&json).map_err(|error| error.to_string().into())
}

pub(super) fn go_to_entry(shared: &Shared, index: usize) {
    {
        let state = shared.borrow();
        if index == state.entry {
            return;
        }
        let _ = state.window.location().set_hash(&state.entries[index].id);
    }
    open_entry(shared, index);
}

pub(super) fn load_glove(shared: &Shared) {
    let (window, selected, signal) = {
        let mut app = shared.borrow_mut();
        if let Some(previous) = app.glove_pending.take() {
            previous.abort();
        }
        app.glove_pending = AbortController::new().ok();
        (
            app.window.clone(),
            app.setting("glove-select"),
            app.glove_pending.as_ref().map(AbortController::signal),
        )
    };
    let shared = shared.clone();
    spawn_local(async move {
        let result = load_model(
            &window,
            &format!("models/{selected}.glb"),
            "",
            signal.as_ref(),
        )
        .await;
        if signal.is_some_and(|signal| signal.aborted()) {
            return;
        }
        let mut app = shared.borrow_mut();
        if app.setting("glove-select") != selected {
            return;
        }
        app.glove_pending = None;
        let view = catalog::View {
            az: 0.5,
            polar: 1.16,
            dist: 5.1,
        };
        if app.glove.is_none() {
            app.glove = Scene::new(app.element("glove-canvas").unchecked_into()).ok();
        }
        let Some(scene) = &mut app.glove else {
            return;
        };
        let loaded = match result {
            Ok(Loaded::Decoded(model)) => scene.load_decoded(model, &view),
            Ok(Loaded::Glb(bytes)) => {
                let entry = catalog::model_entries()
                    .map_err(|error| error.to_string())
                    .and_then(|entries| {
                        entries
                            .into_iter()
                            .last()
                            .ok_or_else(|| "Catalog is empty".into())
                    });
                entry
                    .and_then(|mut entry| {
                        entry.parts.clear();
                        Model::load(&bytes, &entry)
                    })
                    .and_then(|model| scene.load(model, &view))
            }
            Err(error) => Err(error
                .as_string()
                .unwrap_or_else(|| "Hand model is unavailable".into())),
            _ => return,
        };
        match loaded {
            Ok(()) => scene.draw(None),
            Err(error) => app.text("haptic-state", &error),
        }
    });
}
