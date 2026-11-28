// The tree of a folder, as `ink push` makes it (`uses.tree/v1`): every file by path, hash and
// size, sorted by the bytes of its path. The server builds the same tree from a zip, and a test
// holds this one to the Rust side's list for the vault fixture.

import { blake3 } from "../../../crates/surface/web/src/blake3.js";
import { Skip, type Files } from "./files.ts";

/** One file of the tree. */
export interface Leaf {
  path: string;
  hash: string;
  size: number;
}

/** The files of a folder, read and hashed once. */
export class Tree {
  static readonly SCHEMA = "uses.tree/v1";

  readonly leaves: Leaf[];

  private constructor(leaves: Leaf[]) {
    this.leaves = leaves;
  }

  /** The tree of `files`: what `Skip` keeps, sorted, each file hashed as it is read. */
  static async of(files: Files, progress: (done: number, total: number) => void = () => {}): Promise<Tree> {
    const paths = (await files.list()).filter((path) => Skip.keeps(path)).sort(Tree.order);
    const leaves: Leaf[] = [];
    for (const [index, path] of paths.entries()) {
      progress(index, paths.length);
      const bytes = await files.read(path);
      leaves.push({ path, hash: Tree.hex(blake3(bytes)), size: bytes.length });
    }
    return new Tree(leaves);
  }

  /** The order of a tree: the bytes of the path, which is not the order of a string's code units. */
  static order(a: string, b: string): number {
    return Buffer.compare(Buffer.from(a), Buffer.from(b));
  }

  /** A hash as the 64 lower-case hex digits a tree writes. */
  static hex(bytes: Uint8Array): string {
    return Buffer.from(bytes).toString("hex");
  }

  /** The document the server reads. */
  json(): Uint8Array {
    return new TextEncoder().encode(JSON.stringify({ schema: Tree.SCHEMA, files: this.leaves }));
  }
}
