// How a request leaves the plugin. The plugin sends through Obsidian's `requestUrl` (the API sends
// no CORS headers, so a page's `fetch` from the app would fail); a test sends through `fetch`.

/** A request: everything but the connection. */
export interface Outgoing {
  method: "GET" | "POST" | "PUT";
  url: string;
  headers: Record<string, string>;
  body: Uint8Array;
}

/** An answer: the status and the bytes. */
export interface Incoming {
  status: number;
  body: Uint8Array;
}

/** Sends a request and gives its answer, whatever the status. A failure to get one is an error. */
export interface Transport {
  send(request: Outgoing): Promise<Incoming>;
}

/** A transport over the platform's `fetch`. */
export class FetchTransport implements Transport {
  async send(request: Outgoing): Promise<Incoming> {
    const reply = await fetch(request.url, { method: request.method, headers: request.headers, body: request.method === "GET" ? undefined : request.body });
    return { status: reply.status, body: new Uint8Array(await reply.arrayBuffer()) };
  }
}
