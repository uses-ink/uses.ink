// A server that speaks the source route the way the real one does, in memory: it answers a tree
// with what it lacks, takes blobs in tar batches and checks each by its name, queues a build when
// it has them all, and refuses a request whose signature header does not parse or whose body
// does not match its digest. It checks the shape of the header, not the signature itself: the
// signature is pinned to the Rust verifier by the vectors in vectors.test.ts.

import { blake3 } from "../../../crates/surface/web/src/blake3.js";
import { Base64 } from "../src/key.ts";
import type { Incoming, Outgoing, Transport } from "../src/transport.ts";
import { Tree } from "../src/tree.ts";

/** One request the server saw. */
export interface Seen {
  method: string;
  target: string;
  header: Record<string, string>;
  size: number;
}

/** The fake API. */
export class FakeServer implements Transport {
  readonly seen: Seen[] = [];
  readonly held = new Set<string>();
  /** When set, every request is answered with this refusal. */
  refuse: { status: number; problem: string } | undefined;
  /** The most one request may carry, which the tree answer announces as `part`. */
  readonly part: number;
  private readonly site: string;

  constructor(site: string, part = 4096) {
    this.site = site;
    this.part = part;
  }

  async send(request: Outgoing): Promise<Incoming> {
    const url = new URL(request.url);
    const header = FakeServer.header(request.headers["authorization"] ?? "");
    this.seen.push({ method: request.method, target: url.pathname, header, size: request.body.length });
    if (this.refuse) return FakeServer.json(this.refuse.status, { problem: this.refuse.problem, message: "refused on purpose", causes: [] });
    if (url.pathname !== `/v1/sites/${this.site}/source`) return FakeServer.json(404, { problem: "site.missing", message: "no such site", causes: [] });
    if (header["d"] !== Base64.encode(blake3(request.body))) return FakeServer.json(401, { problem: "auth.digest.mismatch", message: "digest", causes: [] });
    return request.method === "POST" ? this.tree(request.body) : this.blobs(request.body);
  }

  private tree(body: Uint8Array): Incoming {
    const tree = JSON.parse(new TextDecoder().decode(body)) as { schema: string; files: { hash: string }[] };
    if (tree.schema !== Tree.SCHEMA) return FakeServer.json(400, { problem: "source.tree.schema", message: tree.schema, causes: [] });
    const missing = [...new Set(tree.files.map((file) => file.hash))].filter((hash) => !this.held.has(hash));
    if (missing.length > 0) return FakeServer.json(200, { state: "missing", tree: "t", missing, part: this.part });
    return FakeServer.json(201, { state: "queued", tree: "t", build: "build-1", files: tree.files.length, bytes: 0 });
  }

  private blobs(body: Uint8Array): Incoming {
    if (body.length > this.part + 4096) return FakeServer.json(413, { problem: "source.part.over", message: "too big", causes: [] });
    for (let at = 0; at + 512 <= body.length && body[at] !== 0; ) {
      const name = Buffer.from(body.subarray(at, at + 100)).toString().replace(/\0.*$/, "");
      const size = parseInt(Buffer.from(body.subarray(at + 124, at + 135)).toString(), 8);
      const bytes = body.subarray(at + 512, at + 512 + size);
      if (Buffer.from(blake3(bytes)).toString("hex") !== name) return FakeServer.json(422, { problem: "source.blob.mismatch", message: name, causes: [] });
      this.held.add(name);
      at += 512 + Math.ceil(size / 512) * 512;
    }
    return FakeServer.json(200, { stored: true });
  }

  private static header(value: string): Record<string, string> {
    const fields: Record<string, string> = {};
    if (!value.startsWith("Ink-Sig-1 ")) return fields;
    for (const pair of value.slice("Ink-Sig-1 ".length).split(", ")) {
      const [name, ...rest] = pair.split("=");
      if (name) fields[name] = rest.join("=");
    }
    return fields;
  }

  private static json(status: number, value: unknown): Incoming {
    return { status, body: new TextEncoder().encode(JSON.stringify(value)) };
  }
}
