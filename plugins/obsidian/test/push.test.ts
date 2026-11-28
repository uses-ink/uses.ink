import assert from "node:assert/strict";
import { test } from "node:test";

import { PluginError, ServerRefused } from "../src/error.ts";
import { Publisher } from "../src/publish.ts";
import { Skip } from "../src/files.ts";
import { Tree } from "../src/tree.ts";
import { FakeServer } from "./fake.ts";
import { SITE, Vault, settings } from "./vault.ts";

const clock = { moment: () => ({ created: 1_795_000_000, nonce: new Uint8Array(16) }) };

function publisher(vault: Vault, server: FakeServer, change = {}, runner?: never) {
  return new Publisher({ settings: settings(change), link: undefined, dir: vault.dir, files: vault.files(), transport: server, clock, runner, say: () => {} });
}

test("a vault is pushed: tree, blobs, tree again, queued", async () => {
  const vault = await Vault.with({ "a.md": "# a", "notes/b.md": "b", ".obsidian/app.json": "{}" });
  const server = new FakeServer(SITE);
  const published = await publisher(vault, server).run();
  assert.equal(published.via, "api");
  assert.equal(published.build, "build-1");
  assert.equal(published.files, 3);
  assert.equal(published.sent, 3);
  assert.deepEqual(server.seen.map((seen) => seen.method), ["POST", "PUT", "POST"]);
  assert.ok(server.seen.every((seen) => seen.target === `/v1/sites/${SITE}/source` && seen.header["k"]?.length === 22));
});

test("a second push sends nothing the site holds", async () => {
  const vault = await Vault.with({ "a.md": "# a" });
  const server = new FakeServer(SITE);
  await publisher(vault, server).run();
  const again = await publisher(vault, server).run();
  assert.equal(again.sent, 0);
  assert.equal(again.held, 1);
});

test("blobs go in batches no larger than the server's part", async () => {
  const vault = await Vault.with({ "a.md": "a".repeat(600), "b.md": "b".repeat(600), "c.md": "c".repeat(600) });
  const server = new FakeServer(SITE, 1000);
  await publisher(vault, server).run();
  assert.equal(server.seen.filter((seen) => seen.method === "PUT").length, 3);
});

test("the plugin's own settings, version control and the plugins folder are never sent", async () => {
  const vault = await Vault.with({
    "a.md": "a",
    ".obsidian/app.json": "{}",
    ".obsidian/plugins/uses-ink/data.json": '{"key":"secret"}',
    ".obsidian/plugins/other/main.js": "x",
    ".git/config": "x",
    "sub/.jj/op": "x",
    ".uses/site": "x",
  });
  const tree = await Tree.of(vault.files());
  assert.deepEqual(tree.leaves.map((leaf) => leaf.path), [".obsidian/app.json", "a.md"]);
  assert.equal(Skip.keeps(".obsidian/plugins/uses-ink/data.json"), false);
  assert.equal(Skip.keeps(".obsidian/pluginsx/a"), true);
});

test("a tree is sorted by the bytes of its paths", async () => {
  const vault = await Vault.with({ "b.md": "1", "B.md": "2", "é.md": "3", "a/z.md": "4", "a.md": "5" });
  const tree = await Tree.of(vault.files());
  assert.deepEqual(tree.leaves.map((leaf) => leaf.path), ["B.md", "a.md", "a/z.md", "b.md", "é.md"]);
});

test("a refusal is a typed error with the server's code", async () => {
  const vault = await Vault.with({ "a.md": "a" });
  const server = new FakeServer(SITE);
  server.refuse = { status: 401, problem: "auth.signature.invalid" };
  await assert.rejects(publisher(vault, server).run(), (error: unknown) => {
    assert.ok(error instanceof ServerRefused);
    assert.equal(error.status, 401);
    assert.equal(error.problem, "auth.signature.invalid");
    assert.match(PluginError.describe(error), /deploy key/);
    return true;
  });
});

test("a missing setting names itself and its fix", async () => {
  const vault = await Vault.with({ "a.md": "a" });
  await assert.rejects(publisher(vault, new FakeServer(SITE), { key: "" }).run(), (error: unknown) => {
    assert.ok(error instanceof PluginError);
    assert.equal(error.code, "plugin.setting.key");
    return true;
  });
  await assert.rejects(
    publisher(vault, new FakeServer(SITE), { key: "nope" }).run(),
    (error: unknown) => error instanceof PluginError && error.code === "plugin.key.prefix",
  );
});
