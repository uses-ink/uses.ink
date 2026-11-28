// The page that sends a folder (decision 0330): a module script served from this host, with no
// inline script. It speaks the protocol of `ink push` to the dashboard's own routes, with the
// session cookie the browser holds and nothing signed: it reads the folder the person chose, writes
// the `uses.tree/v1` document of it, posts it, sends the blobs the server says it lacks in tar
// batches, and posts the tree again until the server queues a build. A page with no script posts a
// zip through the form instead, and the server enforces every budget either way.
import { hex } from "/blake3.js";

const SKIPPED = new Set([".git", ".jj", ".uses"]);
const ROUNDS = 3;
const form = document.querySelector("[data-upload]");
const input = form && form.querySelector("[data-upload-folder]");
const say = (message) => {
  document.querySelector("[data-upload-status]").textContent = message;
};

// The bytes of a string, which is the order a path is sorted in.
const encode = (text) => new TextEncoder().encode(text);
const order = (a, b) => {
  const [x, y] = [encode(a), encode(b)];
  for (let i = 0; i < Math.min(x.length, y.length); i++) if (x[i] !== y[i]) return x[i] - y[i];
  return x.length - y.length;
};

// The files of the chosen folder: the folder's own name is not part of a path, and the folders of
// version control are never sent, as `ink push` never sends them.
function chosen(files) {
  return Array.from(files, (file) => ({ path: file.webkitRelativePath.split("/").slice(1).join("/"), file }))
    .filter((entry) => entry.path && !entry.path.split("/").some((part) => SKIPPED.has(part)))
    .sort((a, b) => order(a.path, b.path));
}

async function call(path, body, type) {
  const reply = await fetch(path, { method: "POST", credentials: "same-origin", headers: { "content-type": type }, body });
  const json = await reply.json().catch(() => ({}));
  if (!reply.ok) throw refused(json, reply);
  return json;
}

// An error that keeps what the server said: the code, the message and each cause under it.
function refused(json, reply) {
  const causes = (json.causes || []).map((cause) => " because " + cause).join("");
  const error = new Error((json.problem || reply.status) + ": " + (json.message || reply.statusText) + causes);
  error.code = json.problem;
  return error;
}

// A ustar archive of the blobs, each named by its hash, as `ink push` sends them.
function tar(blobs) {
  const parts = [];
  for (const [name, bytes] of blobs) {
    const head = new Uint8Array(512);
    const put = (text, at) => head.set(encode(text), at);
    put(name, 0);
    put("0000644\0", 100);
    put("0000000\0", 108);
    put("0000000\0", 116);
    put(bytes.length.toString(8).padStart(11, "0") + "\0", 124);
    put("00000000000\0", 136);
    put("        ", 148);
    put("0", 156);
    put("ustar\0" + "00", 257);
    put(head.reduce((sum, byte) => sum + byte, 0).toString(8).padStart(6, "0") + "\0 ", 148);
    parts.push(head, bytes, new Uint8Array((512 - (bytes.length % 512)) % 512));
  }
  parts.push(new Uint8Array(1024));
  return new Blob(parts);
}

async function sendBlobs(entries, missing, part) {
  const wanted = new Set(missing);
  let batch = [];
  let size = 0;
  const flush = async () => {
    if (batch.length) await call(form.dataset.blobs, tar(batch), "application/x-tar");
    batch = [];
    size = 0;
  };
  for (const entry of entries) {
    if (!wanted.has(entry.hash)) continue;
    wanted.delete(entry.hash);
    if (size + entry.file.size > part) await flush();
    batch.push([entry.hash, new Uint8Array(await entry.file.arrayBuffer())]);
    size += entry.file.size;
    say("Sending " + entry.path);
  }
  await flush();
}

async function send(files) {
  const entries = [];
  for (const [index, entry] of files.entries()) {
    say("Reading " + (index + 1) + " of " + files.length + ": " + entry.path);
    entries.push({ ...entry, hash: hex(new Uint8Array(await entry.file.arrayBuffer())) });
  }
  const leaves = entries.map((e) => ({ path: e.path, hash: e.hash, size: e.file.size }));
  const tree = JSON.stringify({ schema: "uses.tree/v1", files: leaves });
  for (let round = 0; round < ROUNDS; round++) {
    const state = await call(form.dataset.tree, tree, "application/json");
    if (state.state === "missing") await sendBlobs(entries, state.missing, state.part);
    else return state;
  }
  throw new Error("the server still lacks files after " + ROUNDS + " rounds: send again to resume");
}

async function pick() {
  const files = chosen(input.files);
  if (!files.length) return say("That folder holds no files to send.");
  const total = files.reduce((sum, entry) => sum + entry.file.size, 0);
  const budget = (name) => Number(form.dataset[name]);
  if (files.length > budget("files")) return say("That is " + files.length + " files; this server takes " + budget("files") + ".");
  if (files.some((e) => e.file.size > budget("file"))) return say("A file is over the limit of " + budget("file") + " bytes.");
  if (total > budget("archive")) return say("That is " + total + " bytes; this server takes " + budget("archive") + ".");
  try {
    const done = await send(files);
    say(done.state === "queued" ? "Sent " + done.files + " files. A build is queued: " + done.build + "." : "That build was already queued.");
    form.querySelector("[data-upload-next]").hidden = false;
  } catch (error) {
    say("Not sent. " + error.message);
  }
}

if (input) {
  // The markup has no `webkitdirectory` (the typed HTML has no such attribute), so a folder is chosen only where this script runs.
  input.webkitdirectory = true;
  input.multiple = true;
  form.hidden = false;
  input.addEventListener("change", pick);
}
