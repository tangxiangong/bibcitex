import { SearchScope } from "./prefs";

export interface HelperStatus {
  running: boolean;
  accessibilityTrusted: boolean;
  hotkey: string;
  hotkeyRegistered: boolean;
  hotkeyError: string | null;
  lastError: string | null;
}

export interface HelperCallbacks {
  onStatusChange: (status: HelperStatus) => void;
  onPrefsChanged: (prefs: { scope: SearchScope; format: string; mode: "merged" | "individual" }) => void;
  onPasteFailed: (reason: string, text: string) => void;
}

export class NativeHelperBridge {
  private proc: any = null;
  private stopping = false;
  private status: HelperStatus = {
    running: false,
    accessibilityTrusted: false,
    hotkey: "Option+Shift+C",
    hotkeyRegistered: false,
    hotkeyError: null,
    lastError: null,
  };

  constructor(
    private readonly rootURI: string,
    private readonly version: string,
    private readonly callbacks: HelperCallbacks,
  ) {}

  getStatus(): HelperStatus {
    return { ...this.status };
  }

  private updateStatus(patch: Partial<HelperStatus>): void {
    this.status = { ...this.status, ...patch };
    this.callbacks.onStatusChange(this.getStatus());
  }

  async start(): Promise<void> {
    if (Services.appinfo.OS !== "Darwin") {
      this.updateStatus({
        running: false,
        lastError: "当前版本仅支持 macOS 平台",
      });
      return;
    }

    this.stopping = false;
    const { helperPath, uiPath } = await this.extractBundledAssets();
    const { Subprocess } = ChromeUtils.importESModule(
      "resource://gre/modules/Subprocess.sys.mjs",
    );

    this.proc = await Subprocess.call({
      command: helperPath,
      arguments: ["--ui", uiPath],
      stdout: "pipe",
      stderr: "pipe",
    });

    this.updateStatus({ running: true, lastError: null });
    void this.readStdoutLoop(this.proc);
    void this.readStderrLoop(this.proc);

    this.proc.wait().then(() => {
      this.proc = null;
      if (!this.stopping) {
        this.updateStatus({
          running: false,
          lastError: "原生快捷键组件意外退出",
        });
      }
    });
  }

  send(payload: Record<string, unknown>): void {
    if (!this.proc?.stdin) return;
    try {
      void this.proc.stdin.write(`${JSON.stringify(payload)}\n`);
    } catch (err) {
      Zotero.logError(err);
    }
  }

  async stop(): Promise<void> {
    this.stopping = true;
    const proc = this.proc;
    this.proc = null;
    if (!proc) return;
    try {
      await proc.stdin.write(`${JSON.stringify({ type: "shutdown" })}\n`);
      await proc.stdin.close();
    } catch {
      // Ignore pipe errors during shutdown.
    }
    try {
      await proc.kill(500);
    } catch {
      // Process already exited.
    }
    this.updateStatus({ running: false });
  }

  private async extractBundledAssets(): Promise<{ helperPath: string; uiPath: string }> {
    const baseDir = PathUtils.join(
      Zotero.DataDirectory.dir,
      "bibcitex-quickcite",
      this.version,
    );
    await IOUtils.makeDirectory(baseDir, { ignoreExisting: true, createAncestors: true });

    const helperPath = PathUtils.join(baseDir, "zotero-helper");
    const uiPath = PathUtils.join(baseDir, "picker.html");

    await this.copyResourceToFile("bin/darwin/zotero-helper", helperPath);
    await IOUtils.setPermissions(helperPath, 0o755);
    await this.copyResourceToFile("ui/picker.html", uiPath);

    return { helperPath, uiPath };
  }

  private async copyResourceToFile(relativePath: string, destPath: string): Promise<void> {
    const response = await fetch(`${this.rootURI}${relativePath}`);
    if (!response.ok) {
      throw new Error(`无法读取插件内置资源 ${relativePath} (HTTP ${response.status})`);
    }
    const bytes = new Uint8Array(await response.arrayBuffer());
    await IOUtils.write(destPath, bytes);
  }

  private async readStdoutLoop(proc: any): Promise<void> {
    let buffer = "";
    try {
      while (true) {
        const chunk: string = await proc.stdout.readString();
        if (!chunk) break;
        buffer += chunk;
        let idx = buffer.indexOf("\n");
        while (idx !== -1) {
          const line = buffer.slice(0, idx).trim();
          buffer = buffer.slice(idx + 1);
          if (line) {
            this.handleHelperLine(line);
          }
          idx = buffer.indexOf("\n");
        }
      }
    } catch (err) {
      if (!this.stopping) Zotero.logError(err);
    }
  }

  private async readStderrLoop(proc: any): Promise<void> {
    try {
      while (true) {
        const chunk: string = await proc.stderr.readString();
        if (!chunk) break;
        Zotero.debug(`[BibCiTeX Quick Cite helper] ${chunk.trim()}`);
      }
    } catch {
      // Pipe closed.
    }
  }

  private handleHelperLine(line: string): void {
    let msg: any;
    try {
      msg = JSON.parse(line);
    } catch {
      return;
    }

    switch (msg.type) {
      case "ready":
        this.updateStatus({
          running: true,
          accessibilityTrusted: Boolean(msg.accessibilityTrusted),
          hotkey: String(msg.hotkey || this.status.hotkey),
          hotkeyRegistered: Boolean(msg.hotkeyRegistered),
          hotkeyError: msg.hotkeyError ?? null,
        });
        break;
      case "permissions":
        this.updateStatus({
          accessibilityTrusted: Boolean(msg.accessibilityTrusted),
        });
        break;
      case "hotkey_status":
        this.updateStatus({
          hotkey: String(msg.hotkey || this.status.hotkey),
          hotkeyRegistered: Boolean(msg.registered),
          hotkeyError: msg.error ?? null,
        });
        break;
      case "prefs_changed":
        this.callbacks.onPrefsChanged({
          scope: msg.scope,
          format: String(msg.format || "cite"),
          mode: msg.mode === "individual" ? "individual" : "merged",
        });
        break;
      case "paste_result":
        if (!msg.ok && msg.reason) {
          this.callbacks.onPasteFailed(String(msg.reason), String(msg.text || ""));
        }
        break;
      case "error":
        this.updateStatus({ lastError: String(msg.message || "未知错误") });
        break;
    }
  }
}
