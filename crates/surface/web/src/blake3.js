// BLAKE3 (hash mode, 32 bytes) for the page that sends a folder (decision 0330): the tree of a
// folder names every file by the BLAKE3 hash of its bytes, and WebCrypto has no BLAKE3. This is
// the reference algorithm and nothing else, checked against the `blake3` crate's output for the
// lengths that cross a block, a chunk and a tree level (`plugins/obsidian/test`, the Rust vectors).
// The Obsidian plugin bundles this same file, so there is one copy.

const IV = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
const PERMUTATION = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
const CHUNK_START = 1;
const CHUNK_END = 2;
const PARENT = 4;
const ROOT = 8;
const DERIVE_KEY_CONTEXT = 32;
const DERIVE_KEY_MATERIAL = 64;
const BLOCK = 64;
const CHUNK = 1024;

const rotr = (x, n) => ((x >>> n) | (x << (32 - n))) >>> 0;

function mix(s, a, b, c, d, x, y) {
  s[a] = (s[a] + s[b] + x) >>> 0;
  s[d] = rotr(s[d] ^ s[a], 16);
  s[c] = (s[c] + s[d]) >>> 0;
  s[b] = rotr(s[b] ^ s[c], 12);
  s[a] = (s[a] + s[b] + y) >>> 0;
  s[d] = rotr(s[d] ^ s[a], 8);
  s[c] = (s[c] + s[d]) >>> 0;
  s[b] = rotr(s[b] ^ s[c], 7);
}

function round(s, m) {
  mix(s, 0, 4, 8, 12, m[0], m[1]);
  mix(s, 1, 5, 9, 13, m[2], m[3]);
  mix(s, 2, 6, 10, 14, m[4], m[5]);
  mix(s, 3, 7, 11, 15, m[6], m[7]);
  mix(s, 0, 5, 10, 15, m[8], m[9]);
  mix(s, 1, 6, 11, 12, m[10], m[11]);
  mix(s, 2, 7, 8, 13, m[12], m[13]);
  mix(s, 3, 4, 9, 14, m[14], m[15]);
}

// The 16 words a block of compression makes: the first eight, xored, are the chaining value.
function compress(cv, block, counter, length, flags) {
  const s = [...cv, IV[0], IV[1], IV[2], IV[3], counter >>> 0, Math.floor(counter / 2 ** 32) >>> 0, length, flags];
  let m = block;
  for (let i = 0; i < 7; i++) {
    round(s, m);
    if (i < 6) m = PERMUTATION.map((p) => m[p]);
  }
  for (let i = 0; i < 8; i++) {
    s[i] = (s[i] ^ s[i + 8]) >>> 0;
    s[i + 8] = (s[i + 8] ^ cv[i]) >>> 0;
  }
  return s;
}

function words(bytes, from, length) {
  const out = new Array(16).fill(0);
  for (let i = 0; i < length; i++) out[i >> 2] |= bytes[from + i] << (8 * (i & 3));
  return out.map((word) => word >>> 0);
}

// What a node is before it is finished: the inputs of its last compression.
class Output {
  constructor(cv, block, counter, length, flags) {
    Object.assign(this, { cv, block, counter, length, flags });
  }

  chaining() {
    return compress(this.cv, this.block, this.counter, this.length, this.flags).slice(0, 8);
  }

  root() {
    const out = compress(this.cv, this.block, 0, this.length, this.flags | ROOT);
    const bytes = new Uint8Array(32);
    for (let i = 0; i < 8; i++) for (let j = 0; j < 4; j++) bytes[4 * i + j] = (out[i] >>> (8 * j)) & 255;
    return bytes;
  }
}

// The output of the chunk number `index`, which holds `bytes[from, from + length)`. A `mode` is
// the flag of key derivation, which every compression of the hash carries.
function chunk(bytes, from, length, index, { key, mode }) {
  let cv = key;
  const blocks = Math.max(1, Math.ceil(length / BLOCK));
  for (let b = 0; b < blocks; b++) {
    const size = Math.min(BLOCK, length - b * BLOCK);
    const flags = mode | (b === 0 ? CHUNK_START : 0) | (b === blocks - 1 ? CHUNK_END : 0);
    const out = new Output(cv, words(bytes, from + b * BLOCK, size), index, size, flags);
    if (b === blocks - 1) return out;
    cv = out.chaining();
  }
  throw new Error("a chunk has at least one block");
}

function parent(left, right, { key, mode }) {
  return new Output(key, [...left, ...right], 0, BLOCK, PARENT | mode);
}

// The hash of `bytes` under a key and a mode: the plain hash, or one step of key derivation.
function hashed(bytes, setting) {
  const stack = [];
  const full = Math.max(1, Math.ceil(bytes.length / CHUNK));
  for (let index = 0; index < full - 1; index++) {
    let cv = chunk(bytes, index * CHUNK, CHUNK, index, setting).chaining();
    for (let done = index + 1; done % 2 === 0; done /= 2) cv = parent(stack.pop(), cv, setting).chaining();
    stack.push(cv);
  }
  const last = (full - 1) * CHUNK;
  let output = chunk(bytes, last, bytes.length - last, full - 1, setting);
  while (stack.length > 0) output = parent(stack.pop(), output.chaining(), setting);
  return output.root();
}

/** The BLAKE3 hash of `bytes`, 32 bytes. */
export function blake3(bytes) {
  return hashed(bytes, { key: IV, mode: 0 });
}

/** BLAKE3 key derivation: the 32 bytes `material` makes in the `context` (a string), as `blake3::derive_key`. */
export function deriveKey(context, material) {
  const seed = hashed(new TextEncoder().encode(context), { key: IV, mode: DERIVE_KEY_CONTEXT });
  const key = Array.from({ length: 8 }, (_, i) => new DataView(seed.buffer).getUint32(4 * i, true));
  return hashed(material, { key, mode: DERIVE_KEY_MATERIAL });
}

/** The hash as 64 lower-case hex digits, as the tree writes it. */
export function hex(bytes) {
  return Array.from(blake3(bytes), (byte) => byte.toString(16).padStart(2, "0")).join("");
}
