use futures_util::{StreamExt, stream};
use serde::Deserialize;
use wasm_bindgen::{JsCast, JsValue, prelude::*};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Cache, Headers, MessagePort, RegistrationOptions, Request, RequestMode, Response, ResponseInit,
    ServiceWorkerGlobalScope, ServiceWorkerRegistration, Url, Window,
};

const MANIFEST: &str = "offline-assets.json";

#[derive(Deserialize)]
struct Inventory {
    shell: Vec<String>,
    pack: Vec<String>,
    bytes: u64,
}

pub fn register(window: &Window) {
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
        if let Err(error) = JsFuture::from(registration).await {
            web_sys::console::warn_2(&"Offline registration failed".into(), &error);
        }
    });
}

pub async fn request_pack(window: &Window, port: &MessagePort) -> Result<(), JsValue> {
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

async fn fetch_url(scope: &ServiceWorkerGlobalScope, url: &str) -> Result<Response, JsValue> {
    let response = JsFuture::from(scope.fetch_with_str(url))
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

async fn save(scope: &ServiceWorkerGlobalScope, cache: &Cache, path: &str) -> Result<(), JsValue> {
    let url = scope_url(scope, path)?;
    if cached(cache, &url).await?.is_none() {
        let response = fetch_url(scope, &url).await?;
        JsFuture::from(cache.put_with_str(&url, &response)).await?;
    }
    Ok(())
}

#[wasm_bindgen]
pub async fn install_offline(shell: String) -> Result<(), JsValue> {
    let scope = worker();
    let cache = open(&scope, &shell).await?;
    let url = scope_url(&scope, MANIFEST)?;
    let response = fetch_url(&scope, &url).await?;
    let files = inventory(&response.clone()?).await?;
    JsFuture::from(cache.put_with_str(&url, &response)).await?;
    for chunk in files.shell.chunks(5) {
        let downloads = stream::iter(chunk.iter().map(|name| save(&scope, &cache, name)));
        let mut downloads = downloads.buffer_unordered(5);
        while let Some(result) = downloads.next().await {
            result?;
        }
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
    for value in names.iter() {
        if let Some(name) = value.as_string()
            && ((name.starts_with("praya-rust-shell-") && name != shell)
                || (name.starts_with("praya-rust-pack-") && name != pack))
        {
            JsFuture::from(storage.delete(&name)).await?;
        }
    }
    Ok(())
}

#[wasm_bindgen]
pub async fn respond_offline(
    request: Request,
    shell: String,
    pack: String,
) -> Result<Response, JsValue> {
    let scope = worker();
    let cache = open(&scope, &shell).await?;
    let url = request.url();
    if request.mode() == RequestMode::Navigate {
        let index = scope_url(&scope, "index.html")?;
        if let Some(response) = cached(&cache, &index).await? {
            return Ok(response);
        }
    } else {
        let url_key = Url::new(&url)?;
        url_key.set_search("");
        let key = url_key.href();
        let response = if let Some(response) = cached(&cache, &key).await? {
            Some(response)
        } else if key.starts_with(&scope_url(&scope, "upstream/")?) {
            cached(&open(&scope, &pack).await?, &key).await?
        } else {
            None
        };
        if let Some(response) = response {
            if let Some(range) = request.headers().get("range")? {
                return byte_range(response, &range).await;
            }
            return Ok(response);
        }
    }
    JsFuture::from(scope.fetch_with_request(&request))
        .await?
        .dyn_into()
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
    let mut queue =
        stream::iter(files.pack.iter().map(|name| save(&scope, &cache, name))).buffer_unordered(6);
    let mut complete = 0;
    while let Some(result) = queue.next().await {
        result?;
        complete += 1;
        if complete % 10 == 0 {
            message(&port, "progress", complete, total, files.bytes)?;
        }
    }
    message(&port, "done", total, total, files.bytes)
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
