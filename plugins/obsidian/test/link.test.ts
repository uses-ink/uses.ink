import assert from "node:assert/strict";
import { test } from "node:test";

import { Linked } from "../src/link.ts";

test("a link file is read", () => {
  const link = Linked.parse('schema = "uses.link/v1"\napi = "https://api.uses.ink"\nsite = "abc"\nhandle = "diary"\n');
  assert.deepEqual(link, { api: "https://api.uses.ink", site: "abc", handle: "diary" });
});

test("another schema or a missing field is an error that says which", () => {
  assert.throws(() => Linked.parse('schema = "x"\n'), /uses\.link\/v1/);
  assert.throws(() => Linked.parse('schema = "uses.link/v1"\napi = "a"\n'), /no site/);
});
