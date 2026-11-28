// The plugin: one command, "Publish to uses.ink", and a settings tab. It reads the vault, sends it
// as `ink push` does, and says in a notice what happened or exactly why not.

import { Notice, Plugin } from "obsidian";

import { PluginError } from "./error.ts";
import { Linked, type Link } from "./link.ts";
import { AppTransport, SettingsPanel, VaultFiles } from "./panel.ts";
import { Publisher } from "./publish.ts";
import { Config, DEFAULTS, type Settings } from "./settings.ts";

export default class UsesInk extends Plugin {
  settings: Settings = { ...DEFAULTS };

  async onload(): Promise<void> {
    try {
      this.settings = Config.read(await this.loadData());
    } catch (error) {
      new Notice(`uses.ink: ${PluginError.describe(error)}`, 0);
    }
    this.addCommand({ id: "publish", name: "Publish to uses.ink", callback: () => void this.publish() });
    this.addSettingTab(new SettingsPanel(this.app, this));
  }

  /** The vault's link file, when it holds one; a link that cannot be read is an error to show. */
  private async link(): Promise<Link | undefined> {
    const adapter = this.app.vault.adapter;
    if (!(await adapter.exists(Linked.PATH))) return undefined;
    return Linked.parse(await adapter.read(Linked.PATH));
  }

  async publish(): Promise<void> {
    const notice = new Notice("uses.ink: publishing", 0);
    const say = (line: string): void => void notice.setMessage(`uses.ink: ${line}`);
    try {
      const adapter = this.app.vault.adapter;
      const published = await new Publisher({
        settings: this.settings,
        link: await this.link(),
        dir: VaultFiles.folder(adapter),
        files: new VaultFiles(adapter),
        transport: new AppTransport(),
        say,
      }).run();
      const sent = published.via === "cli" ? "" : `, ${published.sent} sent and ${published.held} already there`;
      notice.setMessage(`uses.ink: build ${published.build} queued for ${published.files} files${sent}`);
    } catch (error) {
      console.error(error);
      notice.setMessage(`uses.ink: ${PluginError.describe(error)}`);
    }
  }
}
