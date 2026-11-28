import assert from "node:assert/strict";
import { test } from "node:test";

import { CliFailed } from "../src/error.ts";
import type { Ran, Runner } from "../src/cli.ts";
import { Publisher } from "../src/publish.ts";
import { FakeServer } from "./fake.ts";
import { SITE, Vault, settings } from "./vault.ts";

class Scripted implements Runner {
  readonly calls: { program: string; args: string[]; dir: string }[] = [];
  private readonly ran: Ran | Error;

  constructor(ran: Ran | Error) {
    this.ran = ran;
  }

  async run(program: string, args: string[], dir: string): Promise<Ran> {
    this.calls.push({ program, args, dir });
    if (this.ran instanceof Error) throw this.ran;
    return this.ran;
  }
}

const link = { api: "https://api.test", site: SITE, handle: "diary" };

async function publish(ran: Ran | Error, mode: "auto" | "cli") {
  const vault = await Vault.with({ "a.md": "a" });
  const runner = new Scripted(ran);
  const server = new FakeServer(SITE);
  const publisher = new Publisher({ settings: settings({ mode, key: "" }), link, dir: vault.dir, files: vault.files(), transport: server, runner, say: () => {} });
  return { runner, server, publisher };
}

test("ink push is run with no shell and its document is read", async () => {
  const doc = JSON.stringify({ schema: "uses.push/v1", build: "b1", files: 4, sent: 1, held: 3 });
  const { runner, publisher } = await publish({ code: 0, out: `${doc}\n`, err: "" }, "cli");
  const published = await publisher.run();
  assert.deepEqual([published.via, published.build, published.sent], ["cli", "b1", 1]);
  assert.deepEqual(runner.calls[0]?.args.slice(0, 2), ["push", "--json"]);
});

test("each exit code is a typed failure", async () => {
  for (const code of [1, 2, 3, 4, 5, 9]) {
    const { publisher } = await publish({ code, out: "", err: "boom" }, "cli");
    await assert.rejects(publisher.run(), (error: unknown) => error instanceof CliFailed && error.exit === code);
  }
});

test("auto falls back to the upload only when ink is missing, and says so", async () => {
  const { PluginError } = await import("../src/error.ts");
  const missing = new PluginError("plugin.cli.missing", "gone", "install");
  const vault = await Vault.with({ "a.md": "a" });
  const server = new FakeServer(SITE);
  const lines: string[] = [];
  const key = settings().key;
  const publisher = new Publisher({ settings: settings({ mode: "auto", key }), link, dir: vault.dir, files: vault.files(), transport: server, runner: new Scripted(missing), say: (line) => lines.push(line) });
  assert.equal((await publisher.run()).via, "api");
  assert.ok(lines.some((line) => line.includes("not installed")));
  const refused = await publish({ code: 3, out: "", err: "" }, "auto");
  await assert.rejects(refused.publisher.run(), CliFailed);
});
