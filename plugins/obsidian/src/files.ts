// The files of a vault, as the plugin sees them: names and bytes, and nothing about where they are.

import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";

/** A folder of files. Paths use `/` and are relative to its root; dot folders are listed. */
export interface Files {
  list(): Promise<string[]>;
  read(path: string): Promise<Uint8Array>;
}

/** What is never sent, as `ink push` never sends version control and as a vault never sends its plugins' data. */
export class Skip {
  private static readonly FOLDERS = new Set([".git", ".jj", ".uses"]);
  /** The folder of plugins: their settings hold keys, this plugin's among them. */
  static readonly PLUGINS = ".obsidian/plugins";

  /** Whether the file at `path` is sent. */
  static keeps(path: string): boolean {
    if (path === Skip.PLUGINS || path.startsWith(`${Skip.PLUGINS}/`)) return false;
    return !path.split("/").some((part) => Skip.FOLDERS.has(part));
  }
}

/** A folder on disk, read with Node. The plugin runs on the desktop, and a test reads a folder the same way. */
export class DirectoryFiles implements Files {
  readonly root: string;

  constructor(root: string) {
    this.root = root;
  }

  async list(): Promise<string[]> {
    const found: string[] = [];
    const walk = async (dir: string, prefix: string): Promise<void> => {
      for (const entry of await readdir(join(this.root, dir), { withFileTypes: true })) {
        const path = prefix + entry.name;
        if (entry.isDirectory()) {
          if (Skip.keeps(`${path}/x`)) await walk(join(dir, entry.name), `${path}/`);
        }
        else if (entry.isFile()) found.push(path);
      }
    };
    await walk("", "");
    return found;
  }

  async read(path: string): Promise<Uint8Array> {
    return new Uint8Array(await readFile(join(this.root, path)));
  }
}
