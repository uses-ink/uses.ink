// A vault in a temporary folder and the files of it, for the tests.

import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

import { DirectoryFiles } from "../src/files.ts";
import { Signer } from "../src/key.ts";
import type { Settings } from "../src/settings.ts";

/** A throwaway vault. */
export class Vault {
  readonly dir: string;

  private constructor(dir: string) {
    this.dir = dir;
  }

  /** A vault holding `files`, by path. */
  static async with(files: Record<string, string | Uint8Array>): Promise<Vault> {
    const vault = new Vault(await mkdtemp(join(tmpdir(), "vault-")));
    for (const [path, bytes] of Object.entries(files)) {
      await mkdir(dirname(join(vault.dir, path)), { recursive: true });
      await writeFile(join(vault.dir, path), bytes);
    }
    return vault;
  }

  files(): DirectoryFiles {
    return new DirectoryFiles(this.dir);
  }
}

/** The site every test publishes to. */
export const SITE = "0123456789abcdef0123456789abcdef";

/** A key text for a seed of 32 bytes of `fill`. */
export function keyText(fill: number): string {
  return `${Signer.PREFIX}${Buffer.alloc(32, fill).toString("base64url")}`;
}

/** Settings for the fake server. */
export function settings(change: Partial<Settings> = {}): Settings {
  return { server: "https://api.test", site: SITE, key: keyText(7), mode: "api", ink: "ink", ...change };
}
