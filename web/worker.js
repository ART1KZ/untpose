// One core of the visitor's computer. The first worker runs the program itself, the others wait to be asked by it.
import { system, Files, Left } from './system.js';

const HERE = 0, TID = 1, ARG = 2;

/** The program itself: files in, files and lines out. */
async function first({ module, memory, bell, args, env, files }) {
  const disk = new Files(files);
  let program, tid = 1;
  const s = system({
    memory: () => memory ?? program.exports.memory, args, env, disk,
    say: (line, fd) => postMessage({ line, fd }),
    // Helpers are awake before the program starts: a browser starts no worker while the one that asked for it waits.
    spawn(arg) {
      const free = tid * 3;
      if (!bell || free + ARG >= bell.length) return -1;
      Atomics.store(bell, free + TID, tid);
      Atomics.store(bell, free + ARG, arg);
      Atomics.store(bell, free + HERE, 1);
      Atomics.notify(bell, free + HERE);
      return tid++;
    },
  });
  program = await WebAssembly.instantiate(module, memory ? { env: { memory }, ...s } : s);
  let code = 0;
  try { program.exports._start(); } catch (e) {
    if (e instanceof Left) code = e.code;
    else { code = 101; postMessage({ line: `error: ${e.message}`, fd: 2 }); }
  }
  s.rest();
  const out = Object.fromEntries([...disk.files.keys()].map(k => [k, disk.take(k)]));
  postMessage({ code, files: out }, Object.values(out).map(x => x.buffer));
}

/** A helper: sleeps until the program wants one more thread, and is that thread from then on. */
async function helper({ module, memory, bell, number }) {
  const s = system({ memory: () => memory, say: (line, fd) => postMessage({ line, fd }) });
  const program = await WebAssembly.instantiate(module, { env: { memory }, ...s });
  postMessage({ ready: true });
  const me = number * 3;
  Atomics.wait(bell, me + HERE, 0);
  try { program.exports.wasi_thread_start(bell[me + TID], bell[me + ARG]); } catch (e) {
    if (!(e instanceof Left)) postMessage({ line: `error: ${e.message}`, fd: 2 });
  }
}

onmessage = e => (e.data.number ? helper : first)(e.data);
