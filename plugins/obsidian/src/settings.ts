// What the plugin keeps in its settings, and what it makes of them when a push is asked for.

import { SettingError } from "./error.ts";
import { Signer } from "./key.ts";
import type { Link } from "./link.ts";

/** How a push is made. `auto` runs `ink push` when the vault is linked to a site and `ink` runs, and uploads itself otherwise. */
export type Mode = "auto" | "api" | "cli";

/** The settings as saved. */
export interface Settings {
  /** The API address, such as `https://api.uses.ink`. */
  server: string;
  /** The site's id, which `ink init --json` prints. */
  site: string;
  /** The deploy key's text, `ink-ed25519-1:...`. It is saved in the vault's plugin folder, which no push sends. */
  key: string;
  mode: Mode;
  /** The `ink` program, for the modes that run it. */
  ink: string;
}

/** A push's settings, checked: every field parsed into what the push uses. */
export interface Checked {
  api: URL;
  /** The authority the server is configured with, which the signature is bound to. */
  audience: string;
  site: string;
  signer: Signer;
}

/** The settings of a plugin that was never set up. */
export const DEFAULTS: Settings = { server: "", site: "", key: "", mode: "auto", ink: "ink" };

/** Reading and checking settings. */
export class Config {
  private static readonly MODES: Mode[] = ["auto", "api", "cli"];

  /** The settings `saved` holds, over the defaults; a field of the wrong type is an error, not a default. */
  static read(saved: unknown): Settings {
    if (saved === null || saved === undefined) return { ...DEFAULTS };
    if (typeof saved !== "object") throw new SettingError("saved", "the saved settings are not an object", "reset the plugin's settings");
    const found = saved as Record<string, unknown>;
    const text = (name: keyof Settings): string => {
      const value = found[name];
      if (value === undefined) return DEFAULTS[name];
      if (typeof value !== "string") throw new SettingError(name, `${name} is saved as ${typeof value}, not text`, `set ${name} again in the plugin's settings`);
      return value;
    };
    const mode = text("mode");
    if (!Config.MODES.includes(mode as Mode)) throw new SettingError("mode", `${mode} is no mode`, `choose one of ${Config.MODES.join(", ")}`);
    return { server: text("server"), site: text("site"), key: text("key"), mode: mode as Mode, ink: text("ink") };
  }

  /** What the settings say, with the vault's link file filling an address or site that is left empty. */
  static fill(settings: Settings, link: Link | undefined): Settings {
    return { ...settings, server: settings.server || link?.api || "", site: settings.site || link?.site || "" };
  }

  /** The settings of an upload by the plugin itself: all of them, parsed. */
  static check(settings: Settings): Checked {
    const missing = (name: string, fix: string): never => {
      throw new SettingError(name, `${name} is not set`, fix);
    };
    if (!settings.server) missing("server", "enter the API address, or run `ink init` in the vault so its link file names it");
    if (!settings.site) missing("site", "enter the site's id, which `ink init --json` prints, or run `ink init` in the vault");
    if (!settings.key) missing("key", "make a deploy key with `ink key add --site <id> --out obsidian.key` and paste its text");
    let api: URL;
    try {
      api = new URL(settings.server);
    } catch (error) {
      throw new SettingError("server", `${settings.server} is not an address`, "write it whole, such as https://api.uses.ink", { cause: error });
    }
    if (api.protocol !== "https:" && api.protocol !== "http:") {
      throw new SettingError("server", `${api.protocol} is not a protocol the API speaks`, "use https");
    }
    if (!/^[0-9a-f]{32}$/.test(settings.site)) {
      throw new SettingError("site", "the site id is 32 lower-case hex digits", "copy it from `ink init --json`, not the handle");
    }
    return { api, audience: api.host.toLowerCase(), site: settings.site, signer: Signer.parse(settings.key) };
  }
}
