// The little that untpose asks of an operating system, for a browser page: files that live in memory, a clock, and helpers for other cores.
// It is the program everybody installs, built for WASI; this file stands where Windows or Linux stands otherwise.

const OK = 0, BAD_FILE = 8, EXISTS = 20, INVALID = 28, IS_DIR = 31, MISSING = 44, NOT_KNOWN = 52, NOT_DIR = 54;
const FILE = 4, FOLDER = 3, CHARACTERS = 2;

export class Left extends Error {
  constructor(code) { super(`left with ${code}`); this.code = code; }
}

/** Files by their whole path, folders as a set of paths. */
export class Files {
  constructor(files = {}) {
    this.files = new Map(Object.entries(files).map(([k, v]) => [Files.clean(k), { data: v, size: v.length }]));
    this.folders = new Set(['', 'tmp']);
  }
  static clean(path) {
    const out = [];
    for (const p of path.split('/')) if (p === '..') out.pop(); else if (p && p !== '.') out.push(p);
    return out.join('/');
  }
  take(path) {
    const f = this.files.get(Files.clean(path));
    return f && f.data.slice(0, f.size);
  }
}

/** What the program may call. `memory` tells where its memory is, `say` gets every line, `spawn` starts one more thread. */
export function system({ memory, args = [], env = {}, disk = new Files(), say = () => {}, spawn = () => -1 }) {
  const words = new TextEncoder(), letters = new TextDecoder();
  const view = () => new DataView(memory().buffer), bytes = () => new Uint8Array(memory().buffer);
  // Shared memory is copied first: neither text nor random numbers are made in it directly.
  const text = (at, n) => letters.decode(bytes().slice(at, at + n));
  const list = a => a.map(x => words.encode(x + '\0'));
  const argv = list(args), environ = list(Object.entries(env).map(([k, v]) => `${k}=${v}`));
  const sizes = l => (count, all) => {
    view().setUint32(count, l.length, true);
    view().setUint32(all, l.reduce((n, x) => n + x.length, 0), true);
    return OK;
  };
  const put = l => (table, to) => {
    for (const x of l) {
      view().setUint32(table, to, true);
      bytes().set(x, to);
      table += 4; to += x.length;
    }
    return OK;
  };
  const open = new Map([[0, { kind: CHARACTERS }], [1, { kind: CHARACTERS }], [2, { kind: CHARACTERS }], [3, { kind: FOLDER, path: '' }]]);
  let next = 4;
  const lines = { 1: '', 2: '' };
  const tell = (fd, s) => {
    const l = (lines[fd] + s).split('\n');
    lines[fd] = l.pop();
    for (const x of l) say(x, fd);
  };
  const inside = (fd, at, n) => Files.clean(`${open.get(fd)?.path ?? ''}/${text(at, n)}`);
  const pieces = (iovs, n, f) => {
    let sum = 0;
    for (let i = 0; i < n; i++) {
      const at = view().getUint32(iovs + 8 * i, true), len = view().getUint32(iovs + 8 * i + 4, true);
      const did = f(at, len);
      sum += did;
      if (did < len) break;
    }
    return sum;
  };
  const kind = path => disk.files.has(path) ? FILE : disk.folders.has(path) ? FOLDER : 0;
  const stat = (to, path, k) => {
    const v = view();
    for (let i = 0; i < 64; i += 8) v.setBigUint64(to + i, 0n, true);
    v.setUint8(to + 16, k);
    v.setBigUint64(to + 24, 1n, true);
    if (k === FILE) v.setBigUint64(to + 32, BigInt(disk.files.get(path).size), true);
    return OK;
  };
  const now = () => BigInt(Math.round((performance.timeOrigin + performance.now()) * 1e6));
  const known = {
    args_sizes_get: sizes(argv), args_get: put(argv), environ_sizes_get: sizes(environ), environ_get: put(environ),
    clock_time_get(id, _, to) { view().setBigUint64(to, id === 0 ? now() : BigInt(Math.round(performance.now() * 1e6)), true); return OK; },
    clock_res_get(_, to) { view().setBigUint64(to, 1000n, true); return OK; },
    random_get(to, n) {
      for (let i = 0; i < n; i += 65536) bytes().set(crypto.getRandomValues(new Uint8Array(Math.min(65536, n - i))), to + i);
      return OK;
    },
    proc_exit(code) { throw new Left(code); },
    sched_yield: () => OK,
    'thread-spawn': spawn,
    fd_prestat_get(fd, to) {
      if (fd !== 3) return BAD_FILE;
      view().setUint32(to, 0, true); view().setUint32(to + 4, 1, true);
      return OK;
    },
    fd_prestat_dir_name(fd, to) { if (fd !== 3) return BAD_FILE; bytes()[to] = 47; return OK; },
    fd_fdstat_get(fd, to) {
      const f = open.get(fd);
      if (!f) return BAD_FILE;
      view().setUint8(to, f.kind); view().setUint16(to + 2, 0, true);
      view().setBigUint64(to + 8, 0xffffffffn, true); view().setBigUint64(to + 16, 0xffffffffn, true);
      return OK;
    },
    fd_fdstat_set_flags: () => OK, fd_sync: () => OK, fd_datasync: () => OK, fd_filestat_set_times: () => OK, path_filestat_set_times: () => OK,
    fd_filestat_get(fd, to) { const f = open.get(fd); return f ? stat(to, f.path, f.kind) : BAD_FILE; },
    fd_filestat_set_size(fd, n) { const f = open.get(fd)?.file; if (!f) return BAD_FILE; grow(f, Number(n)); f.size = Number(n); return OK; },
    fd_close(fd) { return open.delete(fd) ? OK : BAD_FILE; },
    fd_seek(fd, by, whence, to) {
      const f = open.get(fd);
      if (!f?.file) return BAD_FILE;
      f.at = Number(by) + (whence === 0 ? 0 : whence === 1 ? f.at : f.file.size);
      view().setBigUint64(to, BigInt(f.at), true);
      return OK;
    },
    fd_tell(fd, to) { return known.fd_seek(fd, 0n, 1, to); },
    fd_read(fd, iovs, n, to) {
      const f = open.get(fd);
      if (!f) return BAD_FILE;
      const sum = f.file ? pieces(iovs, n, (at, len) => {
        const part = f.file.data.subarray(f.at, Math.min(f.at + len, f.file.size));
        bytes().set(part, at);
        f.at += part.length;
        return part.length;
      }) : 0;
      view().setUint32(to, sum, true);
      return OK;
    },
    fd_write(fd, iovs, n, to) {
      const f = open.get(fd);
      if (!f) return BAD_FILE;
      const sum = pieces(iovs, n, (at, len) => {
        if (fd < 3) tell(fd, text(at, len));
        else {
          grow(f.file, f.at + len);
          f.file.data.set(bytes().subarray(at, at + len), f.at);
          f.at += len;
          f.file.size = Math.max(f.file.size, f.at);
        }
        return len;
      });
      view().setUint32(to, sum, true);
      return OK;
    },
    fd_readdir(fd, to, room, cookie, used) {
      const d = open.get(fd);
      if (d?.kind !== FOLDER) return BAD_FILE;
      const under = p => p !== d.path && (p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '') === d.path;
      const all = [...disk.files.keys(), ...disk.folders].filter(under).sort();
      let at = 0;
      for (let i = Number(cookie); i < all.length && at < room; i++) {
        const name = words.encode(all[i].slice(all[i].lastIndexOf('/') + 1));
        const entry = new Uint8Array(24 + name.length), v = new DataView(entry.buffer);
        v.setBigUint64(0, BigInt(i + 1), true); v.setUint32(16, name.length, true); v.setUint8(20, kind(all[i]));
        entry.set(name, 24);
        const part = entry.subarray(0, room - at);
        bytes().set(part, to + at);
        at += part.length;
      }
      view().setUint32(used, at, true);
      return OK;
    },
    path_open(fd, _, at, n, how, _rights, _more, flags, to) {
      const path = inside(fd, at, n), k = kind(path);
      const make = how & 1, folder = how & 2, only = how & 4, empty = how & 8;
      if (k === FOLDER) { open.set(next, { kind: FOLDER, path }); view().setUint32(to, next++, true); return make ? IS_DIR : OK; }
      if (folder) return k ? NOT_DIR : MISSING;
      if (!k && !make) return MISSING;
      if (k && make && only) return EXISTS;
      if (!k && !disk.folders.has(path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '')) return MISSING;
      if (!k || empty) disk.files.set(path, { data: new Uint8Array(0), size: 0 });
      const file = disk.files.get(path);
      open.set(next, { kind: FILE, path, file, at: flags & 1 ? file.size : 0 });
      view().setUint32(to, next++, true);
      return OK;
    },
    path_filestat_get(fd, _, at, n, to) { const p = inside(fd, at, n), k = kind(p); return k ? stat(to, p, k) : MISSING; },
    path_create_directory(fd, at, n) { const p = inside(fd, at, n); if (kind(p)) return EXISTS; disk.folders.add(p); return OK; },
    path_unlink_file(fd, at, n) { return disk.files.delete(inside(fd, at, n)) ? OK : MISSING; },
    path_remove_directory(fd, at, n) { return disk.folders.delete(inside(fd, at, n)) ? OK : MISSING; },
    path_rename(fd, at, n, other, to, m) {
      const a = inside(fd, at, n), b = inside(other, to, m), f = disk.files.get(a);
      if (!f) return MISSING;
      disk.files.delete(a); disk.files.set(b, f);
      return OK;
    },
    path_readlink: () => INVALID,
  };
  const grow = (f, n) => {
    if (n <= f.data.length) return;
    const more = new Uint8Array(Math.max(n, f.data.length * 2, 4096));
    more.set(f.data.subarray(0, f.size));
    f.data = more;
  };
  // Whatever else it asks for does not exist here, and it is told so.
  const all = new Proxy(known, { get: (o, k) => o[k] ?? (() => NOT_KNOWN), has: () => true });
  return { wasi_snapshot_preview1: all, wasi: all, rest: () => { for (const fd of [1, 2]) if (lines[fd]) say(lines[fd], fd); } };
}
