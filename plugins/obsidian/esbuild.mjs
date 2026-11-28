// Bundles src/main.ts into main.js, the one file Obsidian loads. `obsidian` and Node's own
// modules are left out: the app provides them.
import { builtinModules } from "node:module";
import { build } from "esbuild";

await build({
  entryPoints: ["src/main.ts"],
  bundle: true,
  format: "cjs",
  platform: "node",
  target: "es2022",
  outfile: "main.js",
  external: ["obsidian", ...builtinModules, ...builtinModules.map((name) => `node:${name}`)],
  logLevel: "info",
});
