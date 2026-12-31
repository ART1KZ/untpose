// Runs untpose on this page: `await untpose(['move', 'hero.glb', 'keys.json', 'out.glb'], { 'hero.glb': bytes, 'keys.json': bytes })`.
const cores = () => Math.max(1, Math.min(12, (navigator.hardwareConcurrency || 4) - 1));
const many = () => globalThis.crossOriginIsolated && typeof SharedArrayBuffer !== 'undefined';
let modules = {};
const ears = new Set();

/** The program is fetched once. `onPart` hears how much of it is here, from 0 to 1. */
export function load(onPart) {
  if (onPart) ears.add(onPart);
  const name = many() ? 'untpose-threads.wasm.gz' : 'untpose.wasm.gz';
  return modules[name] ??= (async () => {
    const r = await fetch(new URL(name, import.meta.url));
    if (!r.ok) throw new Error(`${name}: ${r.status}`);
    const all = +r.headers.get('content-length') || Infinity;
    let have = 0;
    const count = new TransformStream({ transform(part, out) { have += part.length; for (const f of ears) f(Math.min(1, have / all)); out.enqueue(part); } });
    const plain = r.body.pipeThrough(count).pipeThrough(new DecompressionStream('gzip'));
    const module = await WebAssembly.compileStreaming(new Response(plain, { headers: { 'content-type': 'application/wasm' } }));
    ears.clear();
    return module;
  })().catch(e => { modules = {}; throw e; });
}

/** As much shared memory as this device allows: a phone gives less than a computer. */
function room() {
  for (const maximum of [32768, 16384, 8192]) {
    try { return new WebAssembly.Memory({ initial: 1024, maximum, shared: true }); } catch { /* less, then */ }
  }
  throw new Error('this device has too little memory for it');
}

/** One run. Gives `{ code, files, lines }`; `signal` stops it. */
export async function untpose(args, files, { onLine = () => {}, signal, threads = cores() } = {}) {
  signal?.throwIfAborted();
  const module = await load(), team = [];
  signal?.throwIfAborted();
  const shared = WebAssembly.Module.imports(module).some(i => i.kind === 'memory');
  const n = shared ? threads : 1;
  const memory = shared ? room() : undefined;
  const bell = shared ? new Int32Array(new SharedArrayBuffer(12 * (n + 1))) : undefined;
  const env = { UNTPOSE_NO_UPDATE_CHECK: '1', RAYON_NUM_THREADS: String(n), RUST_BACKTRACE: '0' };
  const lines = [];
  try {
    return await new Promise((done, fail) => {
      signal?.addEventListener('abort', () => fail(new DOMException('stopped', 'AbortError')));
      const start = data => {
        const w = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
        team.push(w);
        w.onerror = e => fail(new Error(e.message || 'the worker did not start'));
        w.postMessage(data);
        return w;
      };
      const hear = d => {
        if (d.line !== undefined) { lines.push(d.line); onLine(d.line, d.fd); }
        // The program waits for a helper that is gone, and would do so forever.
        if (d.broken !== undefined) fail(new Error(d.broken));
      };
      let ready = 0;
      const go = () => {
        start({ module, memory, bell, args: ['untpose', ...args], env, files }).onmessage = e => {
          hear(e.data);
          if (e.data.code !== undefined) done({ code: e.data.code, files: e.data.files, lines, threads: n });
        };
      };
      if (!shared) go();
      else for (let i = 1; i <= n; i++) start({ module, memory, bell, number: i }).onmessage = e => { hear(e.data); if (e.data.ready && ++ready === n) go(); };
    });
  } finally {
    for (const w of team) w.terminate();
  }
}
