// What goes wrong in the plugin, as values with a stable code, a fix and the error beneath them.
// Nothing is swallowed: every catch either rethrows one of these or shows it.

/** A failure the person can act on: a code that does not change, what happened, and what to do. */
export class PluginError extends Error {
  readonly code: string;
  readonly fix: string;

  constructor(code: string, message: string, fix: string, options?: { cause?: unknown }) {
    super(message, options);
    this.name = "PluginError";
    this.code = code;
    this.fix = fix;
  }

  /** The whole account of an error of any kind: code, message, fix, and each cause under it. */
  static describe(error: unknown): string {
    if (!(error instanceof Error)) return `plugin.unknown: ${String(error)}`;
    const head = error instanceof PluginError ? `${error.code}: ${error.message}. ${error.fix}` : `${error.name}: ${error.message}`;
    const below = error.cause === undefined ? "" : `\n  because ${PluginError.describe(error.cause)}`;
    return head + below;
  }
}

/** A setting that is missing or does not hold what it should. */
export class SettingError extends PluginError {
  readonly setting: string;

  constructor(setting: string, message: string, fix: string, options?: { cause?: unknown }) {
    super(`plugin.setting.${setting}`, message, fix, options);
    this.name = "SettingError";
    this.setting = setting;
  }
}

/** The server answered with a refusal: its status, its code and what it said, as the API words it. */
export class ServerRefused extends PluginError {
  readonly status: number;
  readonly problem: string;
  readonly causes: string[];

  constructor(status: number, problem: string, message: string, causes: string[]) {
    super("plugin.server.refused", `the server answered ${status} ${problem}: ${message}`, ServerRefused.fixFor(status, problem));
    this.name = "ServerRefused";
    this.status = status;
    this.problem = problem;
    this.causes = causes;
  }

  private static fixFor(status: number, problem: string): string {
    if (status === 401 || status === 403) return "check the key in the plugin's settings: it must be a deploy key of this site, made with `ink key add`";
    if (problem.startsWith("source.") && status === 413) return "send a smaller vault, or ask the operator to raise the limit it names";
    return "the code names what the server refused; `ink explain` and the docs list each one";
  }
}

/** The server could not be reached, or its answer could not be read. */
export class Unreachable extends PluginError {
  constructor(url: string, options: { cause: unknown }) {
    super("plugin.server.unreachable", `no answer from ${url}`, "check the server address in the plugin's settings and your connection", options);
    this.name = "Unreachable";
  }
}

/** `ink push` ran and did not publish. */
export class CliFailed extends PluginError {
  readonly exit: number;

  constructor(exit: number, meaning: string, fix: string, stderr: string) {
    super("plugin.cli.failed", `\`ink push\` exited ${exit}: ${meaning}${stderr ? ` (${stderr.trim()})` : ""}`, fix);
    this.name = "CliFailed";
    this.exit = exit;
  }
}
