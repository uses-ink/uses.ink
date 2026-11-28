// Which way a push goes, and the push. This is the command's whole logic with Obsidian taken out,
// so a test runs it against a fake server and a fake `ink`.

import { CliPush, type Runner } from "./cli.ts";
import { PluginError, SettingError } from "./error.ts";
import type { Files } from "./files.ts";
import type { Link } from "./link.ts";
import { Push, type Clock, type Pushed } from "./push.ts";
import { Config, type Settings } from "./settings.ts";
import type { Transport } from "./transport.ts";

/** What a publish came to, and which way it went. */
export interface Published extends Pushed {
  via: "cli" | "api";
}

/** Everything a publish needs from the world. */
export interface World {
  settings: Settings;
  /** The vault's link file, when it has one. */
  link: Link | undefined;
  /** The vault's folder on disk, when it has one: a vault on a phone has none. */
  dir: string | undefined;
  files: Files;
  transport: Transport;
  runner?: Runner;
  clock?: Clock;
  say: (line: string) => void;
}

/** Publishing a vault. */
export class Publisher {
  private readonly world: World;

  constructor(world: World) {
    this.world = world;
  }

  /** Pushes the vault by the way the mode says; `auto` runs `ink` for a linked vault and uploads itself otherwise. */
  async run(): Promise<Published> {
    const { mode } = this.world.settings;
    if (mode === "cli") return this.cli();
    if (mode === "api") return this.api();
    if (this.world.link === undefined || this.world.dir === undefined) return this.api();
    try {
      return await this.cli();
    } catch (error) {
      if (!(error instanceof PluginError) || error.code !== "plugin.cli.missing") throw error;
      this.world.say("`ink` is not installed: uploading from the plugin instead");
      return this.api();
    }
  }

  private async cli(): Promise<Published> {
    const { dir, settings, runner } = this.world;
    if (dir === undefined) throw new SettingError("mode", "this vault has no folder on disk, so `ink` cannot run in it", "set the mode to api");
    this.world.say("running `ink push`");
    const pushed = await new CliPush({ runner, program: settings.ink || "ink", dir }).run();
    return { ...pushed, via: "cli" };
  }

  private async api(): Promise<Published> {
    const { settings, link, files, transport, clock, say } = this.world;
    const config = Config.check(Config.fill(settings, link));
    const pushed = await new Push({ config, transport, files, clock, say }).run();
    return { ...pushed, via: "api" };
  }
}
