// The key a deploy key is, and the `Ink-Sig-1` header it signs a request with (docs/auth.md,
// section 5). Ed25519 from the platform's crypto, BLAKE3 from the one file the dashboard's upload
// page uses too. Test vectors from the Rust `sig` crate pin every byte of the header.

import { createPrivateKey, createPublicKey, sign, type KeyObject } from "node:crypto";

import { blake3, deriveKey } from "../../../crates/surface/web/src/blake3.js";
import { PluginError } from "./error.ts";

/** The unpadded base64url the wire uses. */
export class Base64 {
  static encode(bytes: Uint8Array): string {
    return Buffer.from(bytes).toString("base64url");
  }

  /** The `length` bytes of `text`, which must be written in exactly the form `encode` makes. */
  static decode(text: string, length: number): Uint8Array {
    const bytes = new Uint8Array(Buffer.from(text, "base64url"));
    if (bytes.length !== length || Base64.encode(bytes) !== text) {
      throw new PluginError("plugin.key.encoding", `expected ${length} bytes of unpadded base64url`, "paste the key text again, whole");
    }
    return bytes;
  }
}

/** The parts of a request a signature covers. */
export interface Parts {
  audience: string;
  method: string;
  target: string;
  body: Uint8Array;
}

/** What a signature is made at: the time and a fresh nonce, from the clock so a test can fix them. */
export interface Moment {
  created: number;
  nonce: Uint8Array;
}

/** A deploy key: the seed of an Ed25519 key, in the text `ink key add --out` writes. */
export class Signer {
  static readonly PREFIX = "ink-ed25519-1:";
  /** The BLAKE3 context a key id is derived in: changing it changes every key id. */
  static readonly CONTEXT = "uses.ink 2026-11-27 key id v1";
  private static readonly PKCS8 = Buffer.from("302e020100300506032b657004220420", "hex");

  readonly id: string;
  private readonly key: KeyObject;

  private constructor(key: KeyObject, id: string) {
    this.key = key;
    this.id = id;
  }

  /** The signer for the key text `text`, or why it is no key. The text is never put in a message. */
  static parse(text: string): Signer {
    const trimmed = text.trim();
    if (!trimmed.startsWith(Signer.PREFIX)) {
      throw new PluginError("plugin.key.prefix", `the key does not start with \`${Signer.PREFIX}\``, "paste the whole text of the key file made by `ink key add --out`");
    }
    const seed = Base64.decode(trimmed.slice(Signer.PREFIX.length), 32);
    const key = createPrivateKey({ key: Buffer.concat([Signer.PKCS8, seed]), format: "der", type: "pkcs8" });
    const spki = createPublicKey(key).export({ format: "der", type: "spki" });
    const material = new Uint8Array(33);
    material[0] = 1;
    material.set(spki.subarray(spki.length - 32), 1);
    return new Signer(key, Base64.encode(deriveKey(Signer.CONTEXT, material).slice(0, 16)));
  }

  /** The text that is signed: a context line, then one labelled line each. */
  static covered(parts: Parts, moment: Moment, id: string): Uint8Array {
    const lines = [
      "uses.ink ink-sig 1",
      `aud ${parts.audience}`,
      `method ${parts.method}`,
      `target ${parts.target}`,
      `digest ${Base64.encode(blake3(parts.body))}`,
      `created ${moment.created}`,
      `nonce ${Base64.encode(moment.nonce)}`,
      `key ${id}`,
    ];
    return new TextEncoder().encode(`${lines.join("\n")}\n`);
  }

  /** The `Authorization` value for a request of `parts`, made at `moment`. */
  header(parts: Parts, moment: Moment): string {
    const signature = sign(null, Signer.covered(parts, moment, this.id), this.key);
    const digest = Base64.encode(blake3(parts.body));
    return `Ink-Sig-1 k=${this.id}, c=${moment.created}, n=${Base64.encode(moment.nonce)}, d=${digest}, s=${Base64.encode(signature)}`;
  }
}
