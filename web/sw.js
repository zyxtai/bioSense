// The browser requires a service-worker script entry point. Cache policy lives in Rust.
import init, { install_offline, activate_offline, respond_offline, download_offline, remember_model } from "__MODULE__";

const shell = "__SHELL__";
const pack = "__PACK__";
const wasm = new URL("__WASM__", self.registration.scope);
const ready = (async () => {
    const response = await caches.match(wasm.href, { cacheName: shell });
    return init({ module_or_path: response ?? wasm });
})();

self.addEventListener("install", event => {
    event.waitUntil(ready.then(() => install_offline(shell)).then(() => self.skipWaiting()));
});
self.addEventListener("activate", event => {
    event.waitUntil(ready.then(() => activate_offline(shell, pack)).then(() => self.clients.claim()));
});
self.addEventListener("fetch", event => {
    if (event.request.method === "GET" && event.request.url.startsWith(self.registration.scope)) {
        let write;
        const response = ready.then(() => respond_offline(event.request, shell, pack, task => { write = task; }));
        event.respondWith(response);
        event.waitUntil(response.then(() => write).catch(() => {}));
    }
});
self.addEventListener("message", event => {
    if (typeof event.data === "string" && event.data.startsWith("remember:")) {
        event.waitUntil(ready.then(() => remember_model(event.data.slice(9), pack)).catch(() => {}));
    }
    if (event.data === "download" && event.ports.length === 1) {
        const port = event.ports[0];
        event.waitUntil(ready.then(() => download_offline(shell, pack, port))
            .catch(() => port.postMessage({ kind: "error" })));
    }
});
