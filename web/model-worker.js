// Build-time URLs point at the app's existing WASM artifact.
import init, { decode_glb, prepare_photo, cache_worker_model } from "__MODULE__";

const wasm = new URL("__WASM__", import.meta.url);

self.onmessage = async ({ data: { url, entryId, file, retain } }) => {
    try {
        if (file) {
            const [buffer] = await Promise.all([file.arrayBuffer(), init({ module_or_path: wasm })]);
            self.postMessage(prepare_photo(new Uint8Array(buffer)));
            return;
        }
        const [response] = await Promise.all([fetch(url), init({ module_or_path: wasm })]);
        if (!response.ok) throw new Error(`Model request returned HTTP ${response.status}`);
        const saving = retain
            ? cache_worker_model(new URL(".", import.meta.url).href, "__PACK__", response.clone()).catch(() => {})
            : undefined;
        const bytes = new Uint8Array(await response.arrayBuffer());
        const packet = decode_glb(entryId, bytes);
        self.postMessage(packet, packet.slice(1).map(array => array.buffer));
        await saving;
    } catch (error) {
        self.postMessage({ error: (error && error.message) || String(error) });
    } finally {
        self.close();
    }
};
