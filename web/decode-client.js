const startupPath = "upstream/models/animal-cell.glb";
let startup;

// The main binding module is evaluated before Trunk initializes Rust. Begin the
// default worker during WASM startup, when the page has no different deep link.
if (typeof document !== "undefined" && typeof Worker !== "undefined"
    && (!location.hash || location.hash === "#animal")) {
    const controller = new AbortController();
    const promise = request(modelMessage(startupPath, "animal"), controller.signal);
    promise.catch(() => {}); // The app installs its handler after WASM starts.
    const timeout = setTimeout(() => {
        controller.abort();
        startup = undefined;
    }, 15000);
    startup = { controller, promise, timeout };
}

function modelMessage(path, entryId) {
    return {
        url: new URL(path, document.baseURI).href,
        entryId,
        retain: !navigator.serviceWorker?.controller,
    };
}

export async function decodeModel(path, entryId, signal) {
    const initial = startup;
    if (initial) {
        startup = undefined;
        clearTimeout(initial.timeout);
        if (path === startupPath && entryId === "animal" && !signal.aborted) {
            const abort = () => initial.controller.abort(signal.reason);
            signal.addEventListener("abort", abort, { once: true });
            try {
                return await initial.promise;
            } finally {
                signal.removeEventListener("abort", abort);
            }
        }
        initial.controller.abort();
    }
    return request(modelMessage(path, entryId), signal);
}

export function decodePhoto(file) {
    return request({ file });
}

async function request(message, signal) {
    if (signal?.aborted) throw signal.reason;
    const worker = new Worker(new URL("model-worker.js", document.baseURI), { type: "module" });
    let abort;
    let delivered = false;
    try {
        return await new Promise((resolve, reject) => {
            if (signal) {
                abort = () => reject(signal.reason);
                signal.addEventListener("abort", abort, { once: true });
            }
            worker.onmessage = ({ data }) => {
                if (data.error) reject(new Error(data.error));
                else {
                    delivered = true;
                    resolve(data);
                }
            };
            worker.onerror = event => {
                event.preventDefault();
                reject(new Error(event.message || "Model worker could not start"));
            };
            worker.onmessageerror = () => reject(new Error("Model worker returned an unreadable response"));
            worker.postMessage(message);
        });
    } finally {
        if (abort) signal.removeEventListener("abort", abort);
        if (!delivered) worker.terminate();
    }
}
