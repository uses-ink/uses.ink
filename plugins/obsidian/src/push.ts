// A push by the plugin itself: the protocol of `ink push` (decision 0077) over the API, signed
// with a deploy key. The tree goes first; the server says which blobs it lacks; those go in tar
// batches no larger than the server says one request carries; the tree goes again until the server
// queues a build. The server keeps nothing between requests, so running it again resumes.

import { PluginError, ServerRefused, Unreachable } from "./error.ts";
import type { Files } from "./files.ts";
import type { Moment } from "./key.ts";
import type { Checked } from "./settings.ts";
import { Archive } from "./tar.ts";
import { Tree } from "./tree.ts";
import type { Incoming, Transport } from "./transport.ts";

/** What a push came to. */
export interface Pushed {
  build: string;
  files: number;
  /** Files this push sent. */
  sent: number;
  /** Files the site held already. */
  held: number;
}

/** What the server answers `POST` of a tree with. */
type Probed =
  | { state: "missing"; tree: string; missing: string[]; part: number }
  | { state: "queued"; tree: string; build: string; files: number; bytes: number }
  | { state: "duplicate" };

/** Where the time and the nonces come from: the platform in the plugin, fixed values in a test. */
export interface Clock {
  moment(): Moment;
}

/** The platform's clock and randomness. */
export class SystemClock implements Clock {
  moment(): Moment {
    return { created: Math.floor(Date.now() / 1000), nonce: crypto.getRandomValues(new Uint8Array(16)) };
  }
}

/** One push of a folder to a site. */
export class Push {
  /** The rounds of tree, blobs and tree again before it gives up: a blob removed meanwhile is the only reason for a third. */
  static readonly ROUNDS = 3;

  private readonly config: Checked;
  private readonly transport: Transport;
  private readonly files: Files;
  private readonly clock: Clock;
  private readonly say: (line: string) => void;

  constructor(parts: { config: Checked; transport: Transport; files: Files; clock?: Clock; say?: (line: string) => void }) {
    this.config = parts.config;
    this.transport = parts.transport;
    this.files = parts.files;
    this.clock = parts.clock ?? new SystemClock();
    this.say = parts.say ?? (() => {});
  }

  /** Sends the folder. Throws a `PluginError` that says what the server or the network did. */
  async run(): Promise<Pushed> {
    const tree = await Tree.of(this.files, (done, total) => this.say(`reading ${done + 1} of ${total}`));
    const document = tree.json();
    let sent = 0;
    for (let round = 0; round < Push.ROUNDS; round += 1) {
      const probed = Push.probed(await this.call("POST", document, "application/json"));
      if (probed.state === "queued") return { build: probed.build, files: probed.files, sent, held: probed.files - sent };
      if (probed.state === "duplicate") throw new PluginError("plugin.push.duplicate", "a build of this tree is queued already", "wait for it: it publishes what you just sent");
      sent += await this.blobs(tree, probed.missing, probed.part);
    }
    throw new PluginError("plugin.push.rounds", `the server still lacks files after ${Push.ROUNDS} rounds`, "run the command again: it sends only what is missing");
  }

  /** Sends the blobs `missing`, in batches of at most `part` bytes; how many files went. */
  private async blobs(tree: Tree, missing: string[], part: number): Promise<number> {
    const wanted = new Set(missing);
    let batch: { name: string; bytes: Uint8Array }[] = [];
    let size = 0;
    let sent = 0;
    const flush = async (): Promise<void> => {
      if (batch.length > 0) await this.call("PUT", Archive.of(batch), "application/x-tar");
      batch = [];
      size = 0;
    };
    for (const leaf of tree.leaves) {
      if (!wanted.delete(leaf.hash)) continue;
      if (size + leaf.size > part) await flush();
      batch.push({ name: leaf.hash, bytes: await this.files.read(leaf.path) });
      size += leaf.size;
      sent += 1;
      this.say(`sending ${leaf.path}`);
    }
    await flush();
    return sent;
  }

  /** One signed request to the site's source route: its answer as JSON, or the refusal it is. */
  private async call(method: "POST" | "PUT", body: Uint8Array, type: string): Promise<{ state?: string }> {
    const { api, audience, site, signer } = this.config;
    const target = `/v1/sites/${site}/source`;
    const authorization = signer.header({ audience, method, target, body }, this.clock.moment());
    const url = new URL(target, api).toString();
    let reply: Incoming;
    try {
      reply = await this.transport.send({ method, url, headers: { authorization, "content-type": type }, body });
    } catch (error) {
      throw new Unreachable(url, { cause: error });
    }
    return Push.read(reply);
  }

  /** The answer as JSON, or the refusal it is. */
  private static read(reply: Incoming): { state?: string } {
    const text = new TextDecoder().decode(reply.body);
    let json: unknown;
    try {
      json = JSON.parse(text);
    } catch (error) {
      throw new PluginError("plugin.server.unreadable", `the server answered ${reply.status} with something that is not JSON`, "check that the address is the API's, not the dashboard's", { cause: error });
    }
    const found = json as { problem?: string; message?: string; causes?: string[]; state?: string };
    if (reply.status >= 400) {
      throw new ServerRefused(reply.status, found.problem ?? "unknown", found.message ?? text, found.causes ?? []);
    }
    return found;
  }

  /** The answer to a tree: one of the three states the server names. */
  private static probed(found: { state?: string }): Probed {
    if (found.state === "missing" || found.state === "queued" || found.state === "duplicate") return found as Probed;
    throw new PluginError("plugin.server.unreadable", `the server answered a tree with the state ${found.state ?? "(none)"}`, "update the plugin: this server is newer than it");
  }
}

