// A tar archive of blobs, each named by its hash: the batch `PUT /v1/sites/{site}/source` takes.

/** A blob to send, named by its hash. */
export interface Blob {
  name: string;
  bytes: Uint8Array;
}

/** A ustar archive, written the way the server's reader takes it: regular files, an octal size, a checksum that holds. */
export class Archive {
  private static readonly BLOCK = 512;

  /** The archive of `blobs`. */
  static of(blobs: Blob[]): Uint8Array {
    const parts: Uint8Array[] = [];
    for (const blob of blobs) {
      parts.push(Archive.header(blob), blob.bytes, new Uint8Array((Archive.BLOCK - (blob.bytes.length % Archive.BLOCK)) % Archive.BLOCK));
    }
    parts.push(new Uint8Array(Archive.BLOCK * 2));
    return Buffer.concat(parts);
  }

  private static header(blob: Blob): Uint8Array {
    const head = Buffer.alloc(Archive.BLOCK);
    head.write(blob.name, 0, "utf8");
    head.write("0000644\0", 100);
    head.write("0000000\0", 108);
    head.write("0000000\0", 116);
    head.write(`${blob.bytes.length.toString(8).padStart(11, "0")}\0`, 124);
    head.write("00000000000\0", 136);
    head.write("        ", 148);
    head.write("0", 156);
    head.write("ustar\u000000", 257);
    const sum = head.reduce((total, byte) => total + byte, 0);
    head.write(`${sum.toString(8).padStart(6, "0")}\0 `, 148);
    return head;
  }
}
