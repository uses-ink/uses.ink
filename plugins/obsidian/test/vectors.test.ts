// The plugin's BLAKE3 and signer, held to what the Rust `sig` crate makes (vectors.json is
// written by crates/surface/cli/tests/vectors.rs).

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { blake3 } from "../../../crates/surface/web/src/blake3.js";
import { PluginError } from "../src/error.ts";
import { Base64, Signer } from "../src/key.ts";

interface Vectors {
  blake3: { length: number; hash: string }[];
  requests: { key: string; keyId: string; audience: string; method: string; target: string; body: string; created: number; nonce: string; header: string }[];
}

const vectors = JSON.parse(readFileSync(new URL("./vectors.json", import.meta.url), "utf8")) as Vectors;

test("BLAKE3 matches the reference at every length that crosses a boundary", () => {
  assert.equal(vectors.blake3.length, 15);
  for (const { length, hash } of vectors.blake3) {
    const bytes = Uint8Array.from({ length }, (_, index) => index % 251);
    assert.equal(Buffer.from(blake3(bytes)).toString("hex"), hash, `length ${length}`);
  }
});

test("a key's id and every byte of a header match the Rust signer", () => {
  assert.equal(vectors.requests.length, 3);
  for (const request of vectors.requests) {
    const signer = Signer.parse(request.key);
    assert.equal(signer.id, request.keyId);
    const body = new Uint8Array(Buffer.from(request.body, "base64url"));
    const header = signer.header(
      { audience: request.audience, method: request.method, target: request.target, body },
      { created: request.created, nonce: Base64.decode(request.nonce, 16) },
    );
    assert.equal(header, request.header);
  }
});

test("a key that is cut, padded or of another kind is refused", () => {
  const code = (want: string) => (error: unknown) => error instanceof PluginError && error.code === want;
  assert.throws(() => Signer.parse("ink-ed25519-1:abc"), code("plugin.key.encoding"));
  assert.throws(() => Signer.parse("ssh-ed25519 AAAA"), code("plugin.key.prefix"));
});
