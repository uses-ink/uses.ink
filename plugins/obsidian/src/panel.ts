// The parts of the plugin that touch Obsidian: the vault as `Files`, the API's transport, and the
// settings tab. Everything with logic is in the modules this one imports.

import { FileSystemAdapter, PluginSettingTab, Setting, requestUrl, type App, type DataAdapter, type Plugin } from "obsidian";

import { Skip, type Files } from "./files.ts";
import { Config, type Mode, type Settings } from "./settings.ts";
import type { Incoming, Outgoing, Transport } from "./transport.ts";

/** The vault's files through its adapter, which lists dot folders (`.obsidian`) that the vault's own listing hides. */
export class VaultFiles implements Files {
  private readonly adapter: DataAdapter;

  constructor(adapter: DataAdapter) {
    this.adapter = adapter;
  }

  async list(): Promise<string[]> {
    const found: string[] = [];
    const walk = async (folder: string): Promise<void> => {
      const listed = await this.adapter.list(folder);
      found.push(...listed.files);
      for (const child of listed.folders) if (Skip.keeps(`${child}/x`)) await walk(child);
    };
    await walk("/");
    return found;
  }

  async read(path: string): Promise<Uint8Array> {
    return new Uint8Array(await this.adapter.readBinary(path));
  }

  /** The vault's folder on disk, when it is on one. */
  static folder(adapter: DataAdapter): string | undefined {
    return adapter instanceof FileSystemAdapter ? adapter.getBasePath() : undefined;
  }
}

/** Requests through Obsidian, which sends from outside the page: the API's lack of CORS headers does not stop it. */
export class AppTransport implements Transport {
  async send(request: Outgoing): Promise<Incoming> {
    const body = request.body.buffer.slice(request.body.byteOffset, request.body.byteOffset + request.body.byteLength) as ArrayBuffer;
    const reply = await requestUrl({ url: request.url, method: request.method, headers: request.headers, body, throw: false });
    return { status: reply.status, body: new Uint8Array(reply.arrayBuffer) };
  }
}

/** The plugin as the tab needs it. */
export interface Owner extends Plugin {
  settings: Settings;
}

/** The settings tab: the server, the site, the key and the way a push is made. */
export class SettingsPanel extends PluginSettingTab {
  private readonly owner: Owner;

  constructor(app: App, owner: Owner) {
    super(app, owner);
    this.owner = owner;
  }

  display(): void {
    const { containerEl } = this;
    containerEl.empty();
    this.text("Server", "The API address, such as https://api.uses.ink. Left empty, the vault's .uses/site link names it.", "server");
    this.text("Site", "The site's id, from `ink init --json`. Left empty, the link names it.", "site");
    this.text("Deploy key", "The text of a key made with `ink key add --site <id> --out obsidian.key`. It is saved in this vault's plugin folder, which is never published.", "key", true);
    new Setting(containerEl)
      .setName("How to publish")
      .setDesc("Auto runs `ink push` when the vault is linked and `ink` is installed, and uploads from the plugin otherwise.")
      .addDropdown((dropdown) => {
        for (const mode of ["auto", "api", "cli"] as Mode[]) dropdown.addOption(mode, mode);
        dropdown.setValue(this.owner.settings.mode).onChange((value) => this.save({ mode: Config.read({ mode: value }).mode }));
      });
    this.text("The ink program", "Where `ink` is, for the modes that run it.", "ink");
  }

  private text(name: string, description: string, field: "server" | "site" | "key" | "ink", secret = false): void {
    new Setting(this.containerEl).setName(name).setDesc(description).addText((text) => {
      if (secret) text.inputEl.type = "password";
      text.setValue(this.owner.settings[field]).onChange((value) => this.save({ [field]: value.trim() }));
    });
  }

  private save(change: Partial<Settings>): Promise<void> {
    this.owner.settings = { ...this.owner.settings, ...change };
    return this.owner.saveData(this.owner.settings);
  }
}
