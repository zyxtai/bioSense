use futures_util::{StreamExt, stream};
use serde::Deserialize;
use wasm_bindgen::{JsCast, JsValue, prelude::*};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Cache, Headers, MessagePort, RegistrationOptions, Request, RequestCache, RequestInit,
    RequestMode, Response, ResponseInit, ServiceWorkerGlobalScope, ServiceWorkerRegistration, Url,
    Window,
};

const RECENT_LIMIT: u32 = 12;
const MANIFEST: &str = "offline-assets.json";

#[derive(Deserialize)]
struct Inventory {
    shell: Vec<String>,
    pack: Vec<String>,
    bytes: u64,
}

pub fn register(window: &Window, recent_path: Option<String>) {
    let navigator = window.navigator();
    if !js_sys::Reflect::has(&navigator, &"serviceWorker".into()).unwrap_or(false) {
        return;
    }
    let options = RegistrationOptions::new();
    options.set_type("module");
    options.set_update_via_cache(web_sys::ServiceWorkerUpdateViaCache::None);
    let registration = navigator
        .service_worker()
        .register_with_options("./sw.js", &options);
    wasm_bindgen_futures::spawn_local(async move {
        let result = async {
            JsFuture::from(registration).await?;
            if let Some(path) = recent_path {
                let registration = JsFuture::from(navigator.service_worker().ready()?)
                    .await?
                    .dyn_into::<ServiceWorkerRegistration>()?;
                if let Some(worker) = registration.active() {
                    worker.post_message(&format!("remember:{path}").into())?;
                }
            }
            Ok::<(), JsValue>(())
        }
        .await;
        if let Err(error) = result {
            web_sys::console::warn_2(&"Offline registration failed".into(), &error);
        }
    });
}

pub async fn request_pack(window: &Window, port: &MessagePort) -> Result<(), JsValue> {
    register(window, None);
    let workers = window.navigator().service_worker();
    let registration = JsFuture::from(workers.ready()?)
        .await?
        .dyn_into::<ServiceWorkerRegistration>()?;
    let worker = registration
        .active()
        .ok_or("Offline worker is unavailable")?;
    let transfer = js_sys::Array::of1(port.as_ref());
    worker.post_message_with_transferable(&"download".into(), &transfer)
}

fn worker() -> ServiceWorkerGlobalScope {
    js_sys::global().unchecked_into()
}

fn scope_url(scope: &ServiceWorkerGlobalScope, path: &str) -> Result<String, JsValue> {
    Ok(Url::new_with_base(path, &scope.registration().scope())?.href())
}

async fn open(scope: &ServiceWorkerGlobalScope, name: &str) -> Result<Cache, JsValue> {
    JsFuture::from(scope.caches()?.open(name)).await?.dyn_into()
}

async fn cached(cache: &Cache, url: &str) -> Result<Option<Response>, JsValue> {
    Ok(JsFuture::from(cache.match_with_str(url))
        .await?
        .dyn_into()
        .ok())
}

async fn fetch_url(
    scope: &ServiceWorkerGlobalScope,
    url: &str,
    refresh: bool,
) -> Result<Response, JsValue> {
    let request = RequestInit::new();
    if refresh {
        request.set_cache(RequestCache::Reload);
    }
    let response = JsFuture::from(scope.fetch_with_str_and_init(url, &request))
        .await?
        .dyn_into::<Response>()?;
    if !response.ok() {
        return Err(format!("Offline fetch failed ({}): {url}", response.status()).into());
    }
    Ok(response)
}

async fn inventory(response: &Response) -> Result<Inventory, JsValue> {
    let text = JsFuture::from(response.text()?)
        .await?
        .as_string()
        .ok_or("Offline inventory is missing")?;
    serde_json::from_str(&text).map_err(|error| error.to_string().into())
}

async fn save(
    scope: &ServiceWorkerGlobalScope,
    cache: &Cache,
    path: &str,
    refresh: bool,
) -> Result<(), JsValue> {
    let url = scope_url(scope, path)?;
    if cached(cache, &url).await?.is_none() {
        let response = fetch_url(scope, &url, refresh).await?;
        JsFuture::from(cache.put_with_str(&url, &response)).await?;
    }
    Ok(())
}

#[wasm_bindgen]
pub async fn install_offline(shell: String) -> Result<(), JsValue> {
    let scope = worker();
    let cache = open(&scope, &shell).await?;
    let url = scope_url(&scope, MANIFEST)?;
    let response = fetch_url(&scope, &url, true).await?;
    let files = inventory(&response.clone()?).await?;
    JsFuture::from(cache.put_with_str(&url, &response)).await?;
    let mut downloads = stream::iter(files.shell.iter().map(|name| {
        // Hashed outputs already identify their contents and can reuse the HTTP cache.
        let refresh = !name.starts_with("praya-touch-rs-")
            && !name.starts_with("style-")
            && !name.starts_with("snippets/");
        save(&scope, &cache, name, refresh)
    }))
    .buffer_unordered(5);
    while let Some(result) = downloads.next().await {
        result?;
    }
    Ok(())
}

#[wasm_bindgen]
pub async fn activate_offline(shell: String, pack: String) -> Result<(), JsValue> {
    let scope = worker();
    let storage = scope.caches()?;
    let names = JsFuture::from(storage.keys())
        .await?
        .dyn_into::<js_sys::Array>()?;
    for name in names.iter().filter_map(|value| value.as_string()) {
        if name.starts_with("praya-rust-shell-") && name != shell {
            // The old shell shipped these assets eagerly at the original pinned revision.
            if pack.ends_with("609512c8e2c7904ee35ca23cc855f09dc5d1e28c") {
                let previous = open(&scope, &name).await?;
                let keys = JsFuture::from(previous.keys())
                    .await?
                    .dyn_into::<js_sys::Array>()?;
                let packed = open(&scope, &pack).await?;
                let upstream = scope_url(&scope, "upstream/")?;
                for request in keys
                    .iter()
                    .filter_map(|value| value.dyn_into::<Request>().ok())
                {
                    let url = request.url();
                    let migrate = url.strip_prefix(&upstream).is_some_and(|path| {
                        path.starts_with("mediapipe/")
                            || path.starts_with("draco/")
                            || matches!(
                                path,
                                "assets/vision_bundle-Cn77874a.js" | "models/animal-cell.glb"
                            )
                    });
                    if migrate
                        && cached(&packed, &url).await?.is_none()
                        && let Some(response) = cached(&previous, &url).await?
                    {
                        JsFuture::from(packed.put_with_str(&url, &response)).await?;
                    }
                }
            }
            JsFuture::from(storage.delete(&name)).await?;
        }
    }
    Ok(())
}

fn recent_name(pack: &str) -> String {
    format!("{pack}-recent")
}

fn is_model(scope: &ServiceWorkerGlobalScope, url: &str) -> bool {
    scope_url(scope, "upstream/models/").is_ok_and(|prefix| url.starts_with(&prefix))
        && url.ends_with(".glb")
}

async fn save_recent(
    storage: &web_sys::CacheStorage,
    pack: &str,
    url: &str,
    response: &Response,
) -> Result<(), JsValue> {
    let cache = JsFuture::from(storage.open(&recent_name(pack)))
        .await?
        .dyn_into::<Cache>()?;
    JsFuture::from(cache.put_with_str(url, response)).await?;
    let keys = JsFuture::from(cache.keys())
        .await?
        .dyn_into::<js_sys::Array>()?;
    let excess = keys.length().saturating_sub(RECENT_LIMIT) as usize;
    for key in keys
        .iter()
        .filter_map(|value| value.dyn_into::<Request>().ok())
        .filter(|request| !request.url().ends_with("/upstream/models/animal-cell.glb"))
        .take(excess)
    {
        JsFuture::from(cache.delete_with_request(&key)).await?;
    }
    Ok(())
}

// The first decode can start before the service worker controls the page. Save its
// existing response without requesting the model again across the network.
#[wasm_bindgen]
pub async fn cache_worker_model(
    base: String,
    pack: String,
    response: Response,
) -> Result<(), JsValue> {
    let model_root = Url::new_with_base("upstream/models/", &base)?.href();
    let url = response.url();
    if response.status() == 200 && url.starts_with(&model_root) && url.ends_with(".glb") {
        let worker = js_sys::global().unchecked_into::<web_sys::WorkerGlobalScope>();
        save_recent(&worker.caches()?, &pack, &url, &response).await?;
    }
    Ok(())
}

#[wasm_bindgen]
pub async fn remember_model(path: String, pack: String) -> Result<(), JsValue> {
    let scope = worker();
    let url = scope_url(&scope, &path)?;
    if is_model(&scope, &url)
        && cached(&open(&scope, &pack).await?, &url).await?.is_none()
        && cached(&open(&scope, &recent_name(&pack)).await?, &url)
            .await?
            .is_none()
    {
        let response = fetch_url(&scope, &url, false).await?;
        save_recent(&scope.caches()?, &pack, &url, &response).await?;
    }
    Ok(())
}

#[wasm_bindgen]
pub async fn respond_offline(
    request: Request,
    shell: String,
    pack: String,
    keep_alive: js_sys::Function,
) -> Result<Response, JsValue> {
    let scope = worker();
    let url = Url::new(&request.url())?;
    url.set_search("");
    let key = url.href();
    let upstream = key.starts_with(&scope_url(&scope, "upstream/")?);
    let model = is_model(&scope, &key);
    let range = request.headers().get("range")?;
    let lookup = async {
        let cache = open(&scope, &shell).await?;
        if request.mode() == RequestMode::Navigate {
            return cached(&cache, &scope_url(&scope, "index.html")?).await;
        }
        if let Some(response) = cached(&cache, &key).await? {
            return Ok(Some(response));
        }
        if upstream && let Some(response) = cached(&open(&scope, &pack).await?, &key).await? {
            return Ok(Some(response));
        }
        if model {
            return cached(&open(&scope, &recent_name(&pack)).await?, &key).await;
        }
        Ok::<Option<Response>, JsValue>(None)
    }
    .await;
    if let Ok(Some(response)) = lookup {
        if let Some(range) = range {
            return byte_range(response, &range).await;
        }
        return Ok(response);
    }
    let response = JsFuture::from(scope.fetch_with_request(&request))
        .await?
        .dyn_into::<Response>()?;
    if model
        && range.is_none()
        && response.status() == 200
        && let Ok(copy) = response.clone()
    {
        let write = wasm_bindgen_futures::future_to_promise(async move {
            save_recent(&scope.caches()?, &pack, &key, &copy).await?;
            Ok(JsValue::UNDEFINED)
        });
        keep_alive.call1(&JsValue::UNDEFINED, &write)?;
    }
    Ok(response)
}

async fn byte_range(response: Response, range: &str) -> Result<Response, JsValue> {
    let data = JsFuture::from(response.array_buffer()?).await?;
    let bytes = js_sys::Uint8Array::new(&data);
    let length = bytes.length();
    let headers = Headers::new()?;
    let init = ResponseInit::new();
    init.set_headers_headers(&headers);
    headers.set("Accept-Ranges", "bytes")?;
    if let Some((start, end)) = parse_range(range, length) {
        init.set_status(206);
        headers.set(
            "Content-Range",
            &format!("bytes {start}-{}/{length}", end - 1),
        )?;
        headers.set("Content-Length", &(end - start).to_string())?;
        if let Some(kind) = response.headers().get("content-type")? {
            headers.set("Content-Type", &kind)?;
        }
        Response::new_with_opt_js_u8_array_and_init(Some(&bytes.slice(start, end)), &init)
    } else {
        init.set_status(416);
        headers.set("Content-Range", &format!("bytes */{length}"))?;
        Response::new_with_opt_str_and_init(None, &init)
    }
}

fn parse_range(range: &str, length: u32) -> Option<(u32, u32)> {
    if length == 0 {
        return None;
    }
    let (start, end) = range.strip_prefix("bytes=")?.split_once('-')?;
    if start.is_empty() {
        let suffix = end.parse::<u32>().ok()?;
        return (suffix > 0).then_some((length.saturating_sub(suffix), length));
    }
    let start = start.parse::<u32>().ok()?;
    let end = if end.is_empty() {
        length
    } else {
        end.parse::<u32>().ok()?.saturating_add(1).min(length)
    };
    (start < end).then_some((start, end))
}

#[wasm_bindgen]
pub async fn download_offline(
    shell: String,
    pack: String,
    port: MessagePort,
) -> Result<(), JsValue> {
    let scope = worker();
    let shell_cache = open(&scope, &shell).await?;
    let url = scope_url(&scope, MANIFEST)?;
    let response = cached(&shell_cache, &url)
        .await?
        .ok_or("Offline asset inventory is unavailable")?;
    let files = inventory(&response).await?;
    let cache = open(&scope, &pack).await?;
    let total = files.pack.len();
    message(&port, "start", 0, total, files.bytes)?;
    let recent = open(&scope, &recent_name(&pack)).await?;
    let scope_ref = &scope;
    let cache_ref = &cache;
    let recent_ref = &recent;
    let mut queue = stream::iter(files.pack.iter().map(|name| async move {
        let scope = scope_ref;
        let cache = cache_ref;
        if name.starts_with("upstream/models/") {
            let url = scope_url(scope, name)?;
            if cached(cache, &url).await?.is_some() {
                return Ok(());
            }
            if let Some(response) = cached(recent_ref, &url).await? {
                JsFuture::from(cache.put_with_str(&url, &response)).await?;
                return Ok(());
            }
        }
        save(scope, cache, name, false).await
    }))
    .buffer_unordered(6);
    let mut complete = 0;
    let mut failures = 0;
    let mut processed = 0;
    while let Some(result) = queue.next().await {
        if result.is_ok() {
            complete += 1;
        } else {
            failures += 1;
        }
        processed += 1;
        if processed % 10 == 0 {
            message(&port, "progress", complete, total, files.bytes)?;
        }
    }
    message(
        &port,
        if failures == 0 { "done" } else { "partial" },
        complete,
        total,
        files.bytes,
    )
}

fn message(
    port: &MessagePort,
    kind: &str,
    count: usize,
    total: usize,
    bytes: u64,
) -> Result<(), JsValue> {
    let value = js_sys::Object::new();
    for (key, field) in [
        ("kind", kind.into()),
        ("count", (count as f64).into()),
        ("total", (total as f64).into()),
        ("bytes", (bytes as f64).into()),
    ] {
        js_sys::Reflect::set(&value, &key.into(), &field)?;
    }
    port.post_message(&value)
}
