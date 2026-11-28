// The browser side of `cargo xtask shoot` (docs/workflow.md, decision 0240). It reads the plan the
// task wrote (argument 1), drives a headless Chromium to every shot of it and prints each picture
// as base64 between markers, since a farm job's log is the only channel back:
//
//   =====SHOT <name> <bytes> <width>x<height>=====
//   <base64, 100 columns>
//   =====END <name>=====
//
// Every other line it prints starts with `shoot:`. A browser that cannot start, a page that does
// not answer 200 and a picture that cannot be made are errors that name what failed; none is
// swallowed.

import { createRequire } from "node:module";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, normalize } from "node:path";

const require = createRequire(import.meta.url);
const { chromium, firefox } = require("playwright-core");
const UPNG = require("upng-js");

const plan = JSON.parse(readFileSync(process.argv[2], "utf8"));
const TYPES = {
  ".html": "text/html; charset=utf-8", ".css": "text/css", ".js": "text/javascript", ".mjs": "text/javascript",
  ".svg": "image/svg+xml", ".png": "image/png", ".wasm": "application/wasm", ".ttf": "font/ttf",
  ".woff2": "font/woff2", ".woff": "font/woff", ".json": "application/json",
};

/** A server of one folder on loopback, for the mock: files only, no listing, no escape from the root. */
class Folder {
  static start({ root, port }) {
    const server = createServer((request, response) => {
      let path = "";
      try {
        path = normalize(decodeURIComponent(new URL(request.url, "http://x").pathname)).replace(/^(\.\.[/\\])+/, "");
        const bytes = readFileSync(join(root, path));
        response.writeHead(200, { "content-type": TYPES[extname(path)] ?? "application/octet-stream" });
        response.end(bytes);
      } catch (error) {
        response.writeHead(404, { "content-type": "text/plain" });
        response.end(`not found: ${path} (${error.code ?? error.name})`);
      }
    });
    return new Promise((done) => server.listen(port, "127.0.0.1", () => done(server)));
  }
}

const say = (text) => console.log(`shoot: ${text}`);

/** The most bytes of one picture printed in the log, before the palette gets smaller. */
const BUDGET = 500_000;
/** The tallest picture, in pixels: a longer page is cut, which keeps the log small. */
const TALLEST = 9_000;

class Engines {
  /** The ways to start a Chromium, in order: what each is and how it launches. */
  static async list() {
    return [
      { name: "playwright", launch: () => chromium.launch({ headless: true }) },
      {
        name: "sparticuz",
        launch: async () => {
          process.env.AWS_EXECUTION_ENV ??= "AWS_Lambda_nodejs22.x";
          const sparticuz = (await import("@sparticuz/chromium")).default;
          return chromium.launch({
            headless: true,
            executablePath: await sparticuz.executablePath(),
            // its Lambda flags run the browser in one process, which a closed context takes down
            args: sparticuz.args.filter((arg) => arg !== "--single-process" && arg !== "--no-zygote"),
          });
        },
      },
    ];
  }

  /** The first engine that starts, or an error with every cause. */
  static async start() {
    const causes = [];
    for (const engine of await Engines.list()) {
      try {
        const browser = await engine.launch();
        say(`engine ${engine.name} started, chromium ${browser.version()}`);
        return browser;
      } catch (error) {
        say(`engine ${engine.name} failed: ${String(error.message).split("\n").slice(0, 12).join(" | ")}`);
        causes.push(`${engine.name}: ${error.message}`);
      }
    }
    throw new Error(`no browser starts on this host:\n${causes.join("\n")}`);
  }
}

class Picture {
  /** A palette PNG of `png`, with the fewest colours that keep it under the budget. */
  static pack(png) {
    const image = UPNG.decode(png);
    const rgba = UPNG.toRGBA8(image)[0];
    let best = null;
    for (const colours of [256, 128, 64, 32, 16]) {
      best = { bytes: Buffer.from(UPNG.encode([rgba], image.width, image.height, colours)), colours };
      if (best.bytes.length <= BUDGET) break;
    }
    return { ...best, width: image.width, height: image.height };
  }

  /** Prints it between markers. */
  static print(name, picture) {
    console.log(`=====SHOT ${name} ${picture.bytes.length} ${picture.width}x${picture.height}=====`);
    const text = picture.bytes.toString("base64");
    for (let at = 0; at < text.length; at += 100) console.log(text.slice(at, at + 100));
    console.log(`=====END ${name}=====`);
  }
}

class Page {
  constructor(browser, shot, width) {
    this.browser = browser;
    this.shot = shot;
    this.width = width;
    this.name = `${shot.name}-${width}`;
  }

  /**
   * Keeps what the page said, on one line with no control character: a page's console text is the
   * page's to write, and a line of it must not pass for a `=====SHOT` marker of the log.
   */
  note(text) {
    this.notes.push(String(text).replace(/[\p{Cc}\u2028\u2029]+/gu, " "));
  }

  /** Loads the page and returns what the browser said about it. */
  async open() {
    const session = this.shot.login ? SESSIONS.get(this.shot.login) : undefined;
    if (this.shot.login && session === undefined) throw new Error(`no sign-in named ${this.shot.login}`);
    this.context = await this.browser.newContext({
      viewport: { width: this.width, height: 900 },
      deviceScaleFactor: 1,
      reducedMotion: "reduce",
      storageState: session,
    });
    this.page = await this.context.newPage();
    this.notes = [];
    this.page.on("console", (message) => {
      if (["error", "warning"].includes(message.type())) this.note(`console ${message.type()}: ${message.text()}`);
    });
    this.page.on("pageerror", (error) => this.note(`page error: ${error.message}`));
    this.page.on("requestfailed", (request) => this.note(`request failed: ${request.url()} ${request.failure()?.errorText}`));
    this.page.on("response", (response) => {
      if (response.status() >= 400) this.note(`status ${response.status()}: ${response.url()}`);
    });
    const response = await this.page.goto(this.shot.url, { waitUntil: "load" });
    const wanted = this.shot.status ?? 200;
    if (response !== null && response.status() !== wanted) {
      throw new Error(`${this.shot.url} answered ${response.status()}, not ${wanted}`);
    }
    await this.page.evaluate(() => document.fonts.ready);
    if (this.shot.settle > 0) await this.page.waitForTimeout(this.shot.settle);
  }

  /** What the page measures: fonts, overflow, the widest element past the viewport. */
  async measure() {
    const found = await this.page.evaluate(() => {
      const faces = [...document.fonts].map((face) => `${face.family.replaceAll('"', "")} ${face.weight} ${face.status}`);
      const wide = document.documentElement.scrollWidth;
      const past = [...document.querySelectorAll("body *")]
        .filter((el) => el.getBoundingClientRect().right > window.innerWidth + 1)
        .slice(0, 6)
        .map((el) => `${el.tagName.toLowerCase()}.${String(el.className).split(" ")[0]} right=${Math.round(el.getBoundingClientRect().right)}`);
      return { faces, wide, inner: window.innerWidth, past, height: document.documentElement.scrollHeight };
    });
    say(`${this.name}: ${found.height}px tall, scrollWidth ${found.wide} in ${found.inner}${found.wide > found.inner ? " OVERFLOW" : ""}`);
    say(`${this.name}: faces ${found.faces.join("; ") || "none declared"}`);
    if (found.past.length > 0) say(`${this.name}: past the edge ${found.past.join("; ")}`);
    this.notes.forEach((note) => say(`${this.name}: ${note}`));
  }

  /** The box and the type size of every element worth comparing, one line each, in document order. */
  async boxes() {
    if (!this.shot.boxes) return;
    const rows = await this.page.evaluate(() => {
      const picked = "header, header > a, nav a, h1, h2, h3, section, form, input, button, img, svg, footer, footer a, pre, aside, figure, p, li, ul";
      return [...document.querySelectorAll(picked)]
        .filter((el) => !el.closest("svg") || el.tagName.toLowerCase() === "svg")
        .slice(0, 400)
        .map((el) => {
          const box = el.getBoundingClientRect();
          const style = getComputedStyle(el);
          const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 18);
          const label = el.tagName.toLowerCase() + (el.getAttribute("src") ? ` ${el.getAttribute("src")}` : "");
          return `${label} "${text}" x=${Math.round(box.x)} y=${Math.round(box.y + scrollY)} w=${Math.round(box.width)} h=${Math.round(box.height)} fs=${style.fontSize} ls=${style.letterSpacing}`;
        });
    });
    rows.forEach((row) => say(`${this.name}: box ${row}`));
  }

  /** The picture of the whole page. */
  async take() {
    const height = await this.page.evaluate(() => document.documentElement.scrollHeight);
    const clip = height > TALLEST ? { x: 0, y: 0, width: this.width, height: TALLEST } : undefined;
    if (clip) {
      say(`${this.name}: cut at ${TALLEST}px of ${height}px`);
      await this.page.setViewportSize({ width: this.width, height: TALLEST });
    }
    const png = await this.page.screenshot({ fullPage: clip === undefined, clip, type: "png" });
    const picture = Picture.pack(png);
    say(`${this.name}: ${picture.width}x${picture.height}, ${picture.bytes.length} bytes in ${picture.colours} colours`);
    mkdirSync(plan.out, { recursive: true });
    writeFileSync(join(plan.out, `${this.name}.png`), picture.bytes);
    Picture.print(`${this.name}.png`, picture);
  }

  /** The page's own element, found by a selector, or an error that names it. */
  async find(selector) {
    const found = this.page.locator(selector).first();
    if ((await found.count()) === 0) throw new Error(`nothing on ${this.shot.url} matches ${selector}`);
    await found.scrollIntoViewIfNeeded();
    return found;
  }

  /** Puts the element in the state: pointed at, pressed or reached by the keyboard. */
  async act(found, state) {
    const box = await found.boundingBox();
    if (box === null) throw new Error(`${state.selector} has no box to ${state.act}`);
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    await this.page.mouse.move(0, 0);
    if (state.name.includes("boil")) {
      // a boil fetches the other takes the first time a figure is pointed at: point once, let it finish and
      // leave, so the frames at fixed delays measure the redraw and not the network
      await this.page.mouse.move(x, y, { steps: 4 });
      await this.page.waitForTimeout(900);
      await this.page.mouse.move(0, 0);
      await this.page.waitForTimeout(200);
    }
    if (state.act === "hover") await this.page.mouse.move(x, y, { steps: 4 });
    if (state.act === "press") {
      await this.page.mouse.move(x, y, { steps: 4 });
      await this.page.mouse.down();
    }
    if (state.act === "focus") {
      // one Tab first, so the browser takes the focus as the keyboard's and draws its ring
      await this.page.evaluate(() => document.activeElement?.blur());
      await this.page.keyboard.press("Tab");
      await found.focus();
      if (!(await found.evaluate((el) => el === document.activeElement && el.matches(":focus-visible")))) {
        throw new Error(`${state.selector} did not take a visible focus`);
      }
    }
  }

  /** A close picture of every element of the shot in its state, with motion on. */
  async look() {
    if ((this.shot.states ?? []).length === 0) return;
    await this.page.emulateMedia({ reducedMotion: "no-preference" });
    for (const state of this.shot.states) {
      const name = `${this.name}-${state.name}`;
      try {
        const found = await this.find(state.selector);
        await this.act(found, state);
        await this.page.waitForTimeout(state.wait);
        const box = await found.boundingBox();
        const margin = 28;
        const clip = {
          x: Math.max(0, box.x - margin),
          y: Math.max(0, box.y - margin),
          width: Math.min(box.width + margin * 2, this.width),
          height: box.height + margin * 2,
        };
        await Page.save(name, await this.page.screenshot({ clip, type: "png" }));
      } catch (error) {
        failed += 1;
        say(`${name} FAILED: ${error.stack ?? error}`);
      } finally {
        // released away from the element, so a pressed link or button is not clicked
        await this.page.mouse.move(0, 0).catch(() => {});
        await this.page.mouse.up().catch(() => {});
      }
    }
  }

  /** Prints and keeps one picture. */
  static async save(name, png) {
    const picture = Picture.pack(png);
    say(`${name}: ${picture.width}x${picture.height}, ${picture.bytes.length} bytes in ${picture.colours} colours`);
    mkdirSync(plan.out, { recursive: true });
    writeFileSync(join(plan.out, `${name}.png`), picture.bytes);
    Picture.print(`${name}.png`, picture);
  }

  /** The page as it loads, with motion on: the screen at each moment after the load. A screenshot
   * of a page that is drawing itself takes seconds, so the browser streams its frames instead
   * (the screencast of the DevTools protocol) and each moment takes the last frame at or before it. */
  async play() {
    if ((this.shot.motion ?? []).length === 0) return;
    const context = await this.browser.newContext({
      viewport: { width: this.width, height: 900 },
      deviceScaleFactor: 1,
      reducedMotion: "no-preference",
    });
    try {
      const page = await context.newPage();
      const cdp = await context.newCDPSession(page);
      const frames = [];
      cdp.on("Page.screencastFrame", (frame) => {
        frames.push({ at: frame.metadata.timestamp * 1000, data: frame.data });
        cdp.send("Page.screencastFrameAck", { sessionId: frame.sessionId }).catch(() => {});
      });
      await cdp.send("Page.startScreencast", { format: "png", maxWidth: this.width, maxHeight: 900, everyNthFrame: 1 });
      await page.goto(this.shot.url, { waitUntil: "load" });
      const loaded = Date.now();
      await page.waitForTimeout(Math.max(...this.shot.motion) + 800);
      await cdp.send("Page.stopScreencast");
      if (frames.length === 0) throw new Error(`the screencast of ${this.shot.url} made no frame`);
      for (const moment of this.shot.motion) {
        const before = frames.filter((frame) => frame.at <= loaded + moment);
        const frame = before.at(-1) ?? frames[0];
        say(`${this.name}: moment ${moment} ms is the frame at ${Math.round(frame.at - loaded)} ms (${frames.length} frames in all)`);
        await Page.save(`${this.name}-t${String(moment).padStart(4, "0")}`, Buffer.from(frame.data, "base64"));
      }
    } finally {
      await context.close();
    }
  }

  async close() {
    await this.context.close();
  }
}

/**
 * The settled page is the whole drawing (decision 0364). A page that draws itself in must end as the
 * page does for a reader who asks for no motion: each paint-box colour covers as many pixels after
 * the last stroke as it does with the motion off. A fill left partway, shifted or clipped by a
 * browser that reads the animation differently fails here, in every engine this host has.
 */
class Settled {
  /** The fills of the paint box, as the pixels they leave. */
  static PAINT = { bucket: [255, 255, 0], sky: [128, 255, 255], mint: [128, 255, 128], pink: [255, 154, 213] };
  /** The share of a colour the settled page may lack or add. */
  static SLACK = 0.03;
  /** Milliseconds after the load until every drawing has finished, with a margin for a slow host. */
  static WAIT = 7_000;

  /** The pixels of each paint-box colour in a PNG. */
  static count(png) {
    const rgba = new Uint8Array(UPNG.toRGBA8(UPNG.decode(png))[0]);
    const counts = Object.fromEntries(Object.keys(Settled.PAINT).map((name) => [name, 0]));
    for (let at = 0; at < rgba.length; at += 4) {
      for (const [name, [r, g, b]] of Object.entries(Settled.PAINT)) {
        if (Math.abs(rgba[at] - r) < 6 && Math.abs(rgba[at + 1] - g) < 6 && Math.abs(rgba[at + 2] - b) < 6) counts[name] += 1;
      }
    }
    return counts;
  }

  /** The whole page of `url` at `width`, motion as asked, once everything has had time to finish. */
  static async page(browser, url, width, reducedMotion) {
    const context = await browser.newContext({ viewport: { width, height: 900 }, deviceScaleFactor: 1, reducedMotion });
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: "load" });
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(Settled.WAIT);
      return Settled.count(await page.screenshot({ fullPage: true, type: "png" }));
    } finally {
      await context.close();
    }
  }

  /** Checks one shot at one width in one engine; returns whether the settled page is whole. */
  static async check(engine, browser, shot, width) {
    const name = `${shot.name}-${width} settled in ${engine}`;
    const [still, moved] = [
      await Settled.page(browser, shot.url, width, "reduce"),
      await Settled.page(browser, shot.url, width, "no-preference"),
    ];
    let whole = true;
    for (const colour of Object.keys(Settled.PAINT)) {
      const [want, got] = [still[colour], moved[colour]];
      const off = want === 0 ? got : Math.abs(got - want) / want;
      if (off > Settled.SLACK) {
        whole = false;
        say(`${name} FAILED: ${colour} covers ${got} pixels, and ${want} with no motion`);
      }
    }
    say(`${name}: ${whole ? "whole" : "NOT whole"} (${JSON.stringify(moved)} against ${JSON.stringify(still)})`);
    return whole;
  }
}

/** The sessions of the plan's sign-ins, by name: each link is opened once in a browser of its own and its button pressed. */
const SESSIONS = new Map();

class Signin {
  static async all(browser, logins) {
    for (const login of logins) {
      const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
      try {
        const page = await context.newPage();
        const opened = await page.goto(login.url, { waitUntil: "load" });
        if (opened === null || opened.status() !== 200) throw new Error(`sign-in ${login.name} answered ${opened?.status()}`);
        await Promise.all([page.waitForURL((url) => !url.pathname.startsWith("/login/")), page.click("button[type=submit]")]);
        SESSIONS.set(login.name, await context.storageState());
        say(`signed in as ${login.name}, now at ${new URL(page.url()).pathname}`);
      } finally {
        await context.close();
      }
    }
  }
}

const folder = plan.serve ? await Folder.start(plan.serve) : null;
const browser = await Engines.start();
let failed = 0;
if (plan.probe) {
  const page = await browser.newPage();
  await page.setContent("<p style='font:20px Gaegu,serif'>probe</p>");
  say(`probe drew a page, chromium ${browser.version()}`);
} else {
  await Signin.all(browser, plan.logins ?? []);
  for (const shot of plan.shots) {
    for (const width of plan.widths) {
      const page = new Page(browser, shot, width);
      try {
        await page.open();
        await page.measure();
        await page.boxes();
        await page.take();
        await page.look();
        await page.play();
      } catch (error) {
        failed += 1;
        say(`${page.name} FAILED: ${error.stack ?? error}`);
      } finally {
        await page.close().catch((error) => say(`${page.name} close: ${error.message}`));
      }
    }
  }
}
if (!plan.probe) {
  // the owner's browser is not the one this host launches first: Firefox too, when it is installed
  const engines = [["chromium", browser]];
  let other = null;
  try {
    other = await firefox.launch({ headless: true });
    engines.push(["firefox", other]);
  } catch (error) {
    say(`firefox not available, the settled frames are checked in chromium only: ${String(error.message).split("\n")[0]}`);
  }
  for (const shot of plan.shots.filter((shot) => (shot.motion ?? []).length > 0)) {
    for (const width of plan.widths) {
      for (const [engine, instance] of engines) {
        try {
          if (!(await Settled.check(engine, instance, shot, width))) failed += 1;
        } catch (error) {
          failed += 1;
          say(`${shot.name}-${width} settled in ${engine} FAILED: ${error.stack ?? error}`);
        }
      }
    }
  }
  await other?.close();
}
await browser.close();
folder?.close();
if (failed > 0) {
  say(`${failed} shots failed`);
  process.exit(1);
}
