// The part of Obsidian's API the plugin uses, declared here so the plugin type-checks with no
// `obsidian` package installed. Obsidian's own types are the reference; this is a subset of them.

declare module "obsidian" {
  export class App {
    vault: Vault;
  }
  export class Vault {
    adapter: DataAdapter;
  }
  export interface DataAdapter {
    list(path: string): Promise<{ files: string[]; folders: string[] }>;
    readBinary(path: string): Promise<ArrayBuffer>;
    read(path: string): Promise<string>;
    exists(path: string): Promise<boolean>;
  }
  export class FileSystemAdapter implements DataAdapter {
    list(path: string): Promise<{ files: string[]; folders: string[] }>;
    readBinary(path: string): Promise<ArrayBuffer>;
    read(path: string): Promise<string>;
    exists(path: string): Promise<boolean>;
    getBasePath(): string;
  }
  export class Notice {
    constructor(message: string, timeout?: number);
    setMessage(message: string): this;
    hide(): void;
  }
  export class Plugin {
    app: App;
    loadData(): Promise<unknown>;
    saveData(data: unknown): Promise<void>;
    addCommand(command: { id: string; name: string; callback: () => void }): void;
    addSettingTab(tab: PluginSettingTab): void;
  }
  export class PluginSettingTab {
    constructor(app: App, plugin: Plugin);
    containerEl: HTMLElement;
    display(): void;
  }
  export class Setting {
    constructor(container: HTMLElement);
    setName(name: string): this;
    setDesc(description: string): this;
    addText(build: (text: TextComponent) => unknown): this;
    addDropdown(build: (dropdown: DropdownComponent) => unknown): this;
  }
  export interface TextComponent {
    setPlaceholder(text: string): this;
    setValue(value: string): this;
    onChange(listener: (value: string) => unknown): this;
    inputEl: HTMLInputElement;
  }
  export interface DropdownComponent {
    addOption(value: string, label: string): this;
    setValue(value: string): this;
    onChange(listener: (value: string) => unknown): this;
  }
  export function requestUrl(request: {
    url: string;
    method: string;
    headers: Record<string, string>;
    body: ArrayBuffer;
    throw: boolean;
  }): Promise<{ status: number; arrayBuffer: ArrayBuffer }>;
}

/** Obsidian adds `empty` to every element. */
interface HTMLElement {
  empty(): void;
}
