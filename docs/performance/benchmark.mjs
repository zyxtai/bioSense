// Run against a dedicated Chrome DevTools endpoint. See PERFORMANCE.md.
const [baseline, candidate, trials = '3', ...variants] = process.argv.slice(2);
if (!baseline || !candidate || !Number.isInteger(Number(trials)) || Number(trials) < 1) {
    console.error('Usage: node benchmark.mjs BASELINE_URL CANDIDATE_URL [TRIALS] [VARIANT_URLS...]');
    process.exit(1);
}
const browser = await (await fetch(new URL('/json/version', process.env.BIOSENSE_CDP ?? 'http://127.0.0.1:9368'))).json();
const socket = new WebSocket(browser.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
    socket.addEventListener('open', resolve, { once: true });
    socket.addEventListener('error', reject, { once: true });
});
const pending = new Map();
const events = new Map();
let serial = 0;
socket.addEventListener('close', () => {
    for (const request of pending.values()) request.reject(new Error('DevTools connection closed'));
});
socket.addEventListener('message', ({data}) => {
    const message = JSON.parse(data);
    if (message.id) {
        const { resolve, reject } = pending.get(message.id);
        pending.delete(message.id);
        if (message.error) reject(new Error(JSON.stringify(message.error)));
        else resolve(message.result);
    } else {
        for (const fn of events.get(message.sessionId) ?? []) fn(message);
    }
});
function send(method, params = {}, sessionId) {
    const id = ++serial;
    socket.send(JSON.stringify({ id, method, params, sessionId }));
    return new Promise((resolve, reject) => pending.set(id, { resolve, reject }));
}
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
async function page(url, mobile = false, source = '') {
    const { browserContextId } = await send('Target.createBrowserContext');
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId });
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
    const cdp = (name, params) => send(name, params, sessionId);
    const messages = [];
    const network = [];
    events.set(sessionId, [message => {
        if (message.method === 'Runtime.consoleAPICalled' && ['warning','error'].includes(message.params.type)) {
            messages.push(message.params.args.map(arg => arg.description || arg.value));
        }
        if (message.method === 'Runtime.exceptionThrown') messages.push(message.params.exceptionDetails);
        if (message.method === 'Network.requestWillBeSent') network.push(message.params.request.url);
    }]);
    await cdp('Page.enable');
    await cdp('Runtime.enable');
    await cdp('Network.enable');
    await cdp('Performance.enable');
    await cdp('Emulation.setDeviceMetricsOverride', { width: mobile ? 390 : 1440, height: mobile ? 844 : 900, deviceScaleFactor: 1, mobile });
    if (mobile) await cdp('Emulation.setTouchEmulationEnabled', { enabled: true });
    if (source) await cdp('Page.addScriptToEvaluateOnNewDocument', { source });
    await cdp('Page.navigate', { url });
    const run = async (fn, arg) => {
        const response = await cdp('Runtime.evaluate', { expression: '(' + fn.toString() + ')(' + JSON.stringify(arg) + ')', awaitPromise: true, returnByValue: true, userGesture: true });
        if (response.exceptionDetails) throw new Error(response.exceptionDetails.exception?.description || response.exceptionDetails.text);
        return response.result.value;
    };
    const ready = async () => {
        for (let i = 0; i < 120; i++) {
            try {
                const state = await run(() => ({
                    ready: document.title.includes('explorer') && document.readyState === 'complete' && document.querySelector('#status')?.textContent === '',
                    failed: document.querySelector('#status')?.textContent?.includes('unavailable'),
                }));
                if (state.failed) throw new Error('GLB or diagram failed');
                if (state.ready) return;
            } catch (error) {
                if (error.message === 'GLB or diagram failed') throw error;
            }
            await sleep(80);
        }
        throw new Error('Model never became ready for ' + url);
    };
    const close = () => send('Target.disposeBrowserContext', { browserContextId });
    return { cdp, run, messages, network, ready, close };
}
const instrumentation = `
    window.metrics = { draws: 0, firstDraw: null, uploads: 0, reads: [], long: [], matrices: [] };
    new PerformanceObserver(list => metrics.long.push(...list.getEntries().map(x => ({ start: x.startTime, duration: x.duration })))).observe({ type: 'longtask', buffered: true });
    const wrap = (target, method, wrapper) => {
        const original = target[method];
        target[method] = wrapper(original);
    };
    for (const method of ['instantiate', 'instantiateStreaming']) {
        wrap(WebAssembly, method, original => async function(...args) {
            const module = await original.apply(this, args);
            const instance = module.instance || module;
            if (instance.exports.memory) metrics.memory = instance.exports.memory;
            return module;
        });
    }
    const gl = WebGL2RenderingContext.prototype;
    wrap(gl, 'drawElements', original => function(...args) {
        if (this.canvas.id === 'canvas') {
            metrics.firstDraw ??= performance.now();
            metrics.draws++;
        }
        return original.apply(this, args);
    });
    for (const name of ['bufferData', 'texImage2D', 'generateMipmap', 'readPixels', 'getBufferSubData']) {
        wrap(gl, name, original => function(...args) {
            const t = performance.now();
            const result = original.apply(this, args);
            if (this.canvas.id === 'canvas') {
                if (name === 'readPixels' || name === 'getBufferSubData') metrics.reads.push(performance.now() - t);
                else metrics.uploads += performance.now() - t;
            }
            return result;
        });
    }
    wrap(gl, 'uniformMatrix4fv', original => function(...args) {
        if (window.traceMatrices && this.canvas.id === 'canvas') metrics.matrices.push(Array.from(args[2]));
        return original.apply(this, args);
    });
`;
async function cold(url) {
    const p = await page(url, false, instrumentation);
    try {
        await p.ready();
        const result = await p.run(async () => {
            const wait = ms => new Promise(r => setTimeout(r, ms));
            for (let i = 0; !metrics.firstDraw && i < 100; i++) await wait(20);
            const memory = metrics.memory?.buffer.byteLength ?? 0;
            const first = metrics.firstDraw;
            const drawStart = metrics.draws;
            const upload = metrics.uploads;
            await wait(400);
            const idle = metrics.draws - drawStart;
            const v = document.querySelector('#viewport');
            const bounds = v.getBoundingClientRect();
            const samples = [];
            const begin = performance.now();
            let raf;
            let previous = begin;
            const frame = t => { samples.push(t - previous); previous = t; raf = requestAnimationFrame(frame); };
            raf = requestAnimationFrame(frame);
            for (let i = 0; i < 13; i++) {
                v.dispatchEvent(new PointerEvent('pointermove', {
                    bubbles:true, pointerId:1, pointerType:'mouse', clientX:bounds.left + bounds.width * (.36 + i*.024),
                    clientY:bounds.top + bounds.height * (.5 + Math.sin(i) * .13),
                }));
                await wait(54);
            }
            cancelAnimationFrame(raf);
            const quantile = (xs, q) => xs.length ? xs.toSorted((a,b) => a-b)[Math.min(xs.length-1, Math.ceil(xs.length*q)-1)] : null;
            const round = value => value === null ? null : Math.round(value*10)/10;
            const startupTasks = metrics.long.filter(x => x.start < first).map(x => x.duration);
            const switchMs = [];
            for (const [id, name] of [['heart','Heart'],['brain','Brain'],['heart','Heart'],['dna','DNA double helix']]) {
                const start=performance.now();
                location.hash=id;
                for (let i=0;i<200;i++) {
                    if (document.querySelector('h1').textContent===name && !document.querySelector('#status').textContent) break;
                    await wait(16);
                }
                switchMs.push(round(performance.now()-start));
            }
            const switchHeap = metrics.memory?.buffer.byteLength ?? 0;
            const search = document.querySelector('#search');
            document.querySelector('#choose-model').click();
            search.value='heart';
            const searchStart=performance.now();
            search.dispatchEvent(new Event('input'));
            const searchMs=round(performance.now()-searchStart);
            return { first: round(first), memory, switchHeap, switchMs, searchMs, idle, upload: round(upload), p50: round(quantile(samples,.5)),
                p95: round(quantile(samples,.95)), read50: round(quantile(metrics.reads,.50)),
                read95: round(quantile(metrics.reads,.95)), readCount: metrics.reads.length,
                startupLongestTask: Math.max(0,...startupTasks), startupLongTasks:startupTasks.length };
        });
        return { ...result, warnings: p.messages, windowGLB: p.network.filter(url => url.includes('.glb')) };
    } finally { await p.close(); }
}
try {
    for (let trial = 1; trial <= Number(trials); trial++) {
        const builds = [
            ['baseline', baseline],
            ['candidate', candidate],
            ...variants.map(url => [url, url]),
        ];
        for (const [build, url] of builds) {
            console.log(JSON.stringify({ trial, build, ...await cold(url) }));
        }
    }
} finally {
    socket.close();
}
