// The link file `ink init` writes at `.uses/site` (decision 0077): which server and site a folder is
// linked to. It holds no key. The plugin reads it so a vault that `ink` already knows needs no
// second setup.

import { PluginError } from "./error.ts";

/** The link a folder holds. */
export interface Link {
  api: string;
  site: string;
  handle: string;
}

/** Reading the link file. */
export class Linked {
  static readonly PATH = ".uses/site";
  static readonly SCHEMA = "uses.link/v1";

  /** The link `text` holds: `name = "value"` lines of TOML, of the schema `uses.link/v1`. */
  static parse(text: string): Link {
    const values = new Map<string, string>();
    for (const line of text.split("\n")) {
      const found = /^\s*([a-z_]+)\s*=\s*"([^"]*)"\s*(?:#.*)?$/.exec(line);
      if (found?.[1] !== undefined && found[2] !== undefined) values.set(found[1], found[2]);
    }
    const schema = values.get("schema");
    if (schema !== Linked.SCHEMA) {
      throw new PluginError("plugin.link.schema", `${Linked.PATH} is of the schema ${schema ?? "(none)"}, not ${Linked.SCHEMA}`, "run `ink init --force` in the vault to write it again");
    }
    const need = (name: string): string => {
      const value = values.get(name);
      if (value === undefined) throw new PluginError("plugin.link.field", `${Linked.PATH} has no ${name}`, "run `ink init --force` in the vault to write it again");
      return value;
    };
    return { api: need("api"), site: need("site"), handle: need("handle") };
  }
}
