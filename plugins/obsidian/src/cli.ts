// A push by `ink`, for a vault the command line already knows: `ink push --json` from the vault's
// folder, with the link file and the key `ink login` keeps. It is run with no shell and its exit
// code is read as decision 0077 gives it.

import { spawn } from "node:child_process";

import { CliFailed, PluginError } from "./error.ts";
import type { Pushed } from "./push.ts";

/** What a run of a program printed and how it ended. */
export interface Ran {
  code: number;
  out: string;
  err: string;
}

/** Runs a program with no shell. */
export interface Runner {
  run(program: string, args: string[], dir: string): Promise<Ran>;
}

/** The platform's way to run a program. */
export class Spawned implements Runner {
  run(program: string, args: string[], dir: string): Promise<Ran> {
    return new Promise((resolve, reject) => {
      const child = spawn(program, args, { cwd: dir, shell: false, stdio: ["ignore", "pipe", "pipe"] });
      let out = "";
      let err = "";
      child.stdout.on("data", (chunk: Buffer) => (out += chunk.toString()));
      child.stderr.on("data", (chunk: Buffer) => (err += chunk.toString()));
      child.on("error", (error) => reject(new PluginError("plugin.cli.missing", `\`${program}\` could not be run`, "install `ink`, or set the plugin's mode to api", { cause: error })));
      child.on("close", (code) => resolve({ code: code ?? -1, out, err }));
    });
  }
}

/** One `ink push` of a vault. */
export class CliPush {
  /** How long `ink push --wait` waits for the build, in seconds. */
  static readonly WAIT = 120;

  /** What each exit code of `ink push` means, and what to do about it (decision 0077). */
  private static readonly EXITS: Record<number, [string, string]> = {
    1: ["the build was refused", "open the site's Deploys screen: the first problem of the build log is the cause"],
    2: ["the vault is linked to no site", "run `ink init` in the vault"],
    3: ["the key is refused", "run `ink login`, or make a deploy key with `ink key add`"],
    4: ["the network failed, the build failed, or the wait ran out", "run it again: it sends only what is missing"],
    5: ["the deploy is recorded and not live: publishing is paused after a rollback", "run `ink deploy resume`"],
  };

  private readonly runner: Runner;
  private readonly program: string;
  private readonly dir: string;

  constructor(parts: { runner?: Runner; program: string; dir: string }) {
    this.runner = parts.runner ?? new Spawned();
    this.program = parts.program;
    this.dir = parts.dir;
  }

  /** Runs `ink push` and reads its document. */
  async run(): Promise<Pushed> {
    const ran = await this.runner.run(this.program, ["push", "--json", "--wait", String(CliPush.WAIT)], this.dir);
    if (ran.code !== 0) {
      const [meaning, fix] = CliPush.EXITS[ran.code] ?? [`it ended with a code this plugin does not know`, "run `ink push` in a terminal to see what it says"];
      throw new CliFailed(ran.code, meaning, fix, ran.err);
    }
    const line = ran.out.trim().split("\n").pop() ?? "";
    let document: { schema?: string; build?: string; files?: number; sent?: number; held?: number };
    try {
      document = JSON.parse(line);
    } catch (error) {
      throw new PluginError("plugin.cli.unreadable", "`ink push --json` printed no document", "update `ink` and the plugin together", { cause: error });
    }
    if (document.schema !== "uses.push/v1" || document.build === undefined) {
      throw new PluginError("plugin.cli.schema", `\`ink push --json\` printed ${document.schema ?? "no schema"}, not uses.push/v1`, "update `ink` and the plugin together");
    }
    return { build: document.build, files: document.files ?? 0, sent: document.sent ?? 0, held: document.held ?? 0 };
  }
}
