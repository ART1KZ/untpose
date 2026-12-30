// A movement for a character that is here already is a small addition to its file: other words at the front, some numbers at the end.
const JSON_KIND = 0x4e4f534a, BIN_KIND = 0x004e4942;

/** The two halves of a GLB. */
export function halves(glb) {
  const v = new DataView(glb.buffer, glb.byteOffset, glb.byteLength), n = v.getUint32(12, true);
  return { words: glb.subarray(20, 20 + n), numbers: glb.subarray(28 + n, 28 + n + v.getUint32(20 + n, true)) };
}

/** What `whole` has and `character` has not. */
export function part(character, whole) {
  const a = halves(character), b = halves(whole);
  if (!a.numbers.every((x, i) => x === b.numbers[i])) throw new Error('this file does not begin with that character');
  const more = b.numbers.subarray(a.numbers.length), out = new Uint8Array(4 + b.words.length + more.length);
  new DataView(out.buffer).setUint32(0, b.words.length, true);
  out.set(b.words, 4);
  out.set(more, 4 + b.words.length);
  return out;
}

/** The whole file again. */
export function whole(character, part) {
  const { numbers } = halves(character), n = new DataView(part.buffer, part.byteOffset).getUint32(0, true);
  const words = part.subarray(4, 4 + n), more = part.subarray(4 + n), size = numbers.length + more.length;
  const out = new Uint8Array(28 + n + size), v = new DataView(out.buffer);
  [0x46546c67, 2, out.length, n, JSON_KIND].forEach((x, i) => v.setUint32(4 * i, x, true));
  out.set(words, 20);
  v.setUint32(20 + n, size, true);
  v.setUint32(24 + n, BIN_KIND, true);
  out.set(numbers, 28 + n);
  out.set(more, 28 + n + numbers.length);
  return out;
}
