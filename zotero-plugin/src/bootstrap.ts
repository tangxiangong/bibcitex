import { HelperStatus, NativeHelperBridge } from "./helper";
import { loadConfig, PluginConfig, saveConfig } from "./prefs";
import { buildFullSnapshot, getActiveLibraryId, registerZoteroNotifier } from "./sync";

declare global {
  var Zotero: any;
  var Services: any;
  var ChromeUtils: any;
  var IOUtils: any;
  var PathUtils: any;
  var BibCiTeXQuickCite: PluginApi | undefined;
}

export interface PluginApi {
  getConfig(): PluginConfig;
  updateConfig(patch: Partial<PluginConfig>): PluginConfig;
  getStatus(): HelperStatus;
  checkPermissions(): void;
  openPicker(): void;
  resync(): Promise<void>;
}

const MENU_ITEM_ID = "bibcitex-quickcite-open-menu";

let helper: NativeHelperBridge | null = null;
let notifierId: string | null = null;
let prefPaneId: string | null = null;
const windowCleanups = new Map<any, () => void>();

function attachWindow(win: any): void {
  if (!win?.document || windowCleanups.has(win)) return;
  const doc = win.document;

  const toolsPopup = doc.getElementById("menu_ToolsPopup");
  let menuItem: any = null;
  if (toolsPopup && !doc.getElementById(MENU_ITEM_ID)) {
    menuItem = doc.createXULElement("menuitem");
    menuItem.id = MENU_ITEM_ID;
    menuItem.setAttribute("label", "BibCiTeX 快捷引用");
    menuItem.addEventListener("command", () => {
      helper?.send({ type: "open_picker" });
    });
    toolsPopup.appendChild(menuItem);
  }

  const onLibrarySelect = () => {
    helper?.send({
      type: "set_current_library",
      libraryId: getActiveLibraryId(),
    });
  };
  const collectionsTree = doc.getElementById("zotero-collections-tree");
  collectionsTree?.addEventListener("select", onLibrarySelect);

  windowCleanups.set(win, () => {
    collectionsTree?.removeEventListener("select", onLibrarySelect);
    menuItem?.remove();
  });
}

function detachWindow(win: any): void {
  const cleanup = windowCleanups.get(win);
  if (cleanup) {
    cleanup();
    windowCleanups.delete(win);
  }
}

function showZoteroNotice(headline: string, body: string): void {
  try {
    const pw = new Zotero.ProgressWindow({ closeOnClick: true });
    pw.changeHeadline(headline);
    pw.addDescription(body);
    pw.show();
    pw.startCloseTimer(5000);
  } catch {
    Zotero.debug(`[BibCiTeX Quick Cite] ${headline}: ${body}`);
  }
}

async function syncAll(): Promise<void> {
  if (!helper) return;
  const snapshot = await buildFullSnapshot();
  helper.send(snapshot as unknown as Record<string, unknown>);
}

function install(): void {
  // Nothing required at install time.
}

async function startup({
  id,
  version,
  rootURI,
}: {
  id: string;
  version: string;
  rootURI: string;
}): Promise<void> {
  await Zotero.initializationPromise;

  helper = new NativeHelperBridge(rootURI, version, {
    onStatusChange: () => {
      // Preference pane polls or reads live status via global BibCiTeXQuickCite.
    },
    onPrefsChanged: (prefs) => {
      saveConfig(prefs);
    },
    onPasteFailed: (reason) => {
      showZoteroNotice(
        "BibCiTeX 自动粘贴失败",
        `${reason}。生成的引用已保留在剪贴板中，请手动按 ⌘V 粘贴。`,
      );
    },
  });

  const api: PluginApi = {
    getConfig: () => loadConfig(),
    updateConfig: (patch) => {
      const next = saveConfig(patch);
      helper?.send({
        type: "set_config",
        hotkey: next.hotkey,
        scope: next.scope,
        format: next.format,
        mode: next.mode,
      });
      return next;
    },
    getStatus: () =>
      helper?.getStatus() ?? {
        running: false,
        accessibilityTrusted: false,
        hotkey: loadConfig().hotkey,
        hotkeyRegistered: false,
        hotkeyError: null,
        lastError: "组件尚未启动",
      },
    checkPermissions: () => {
      helper?.send({ type: "check_permissions" });
    },
    openPicker: () => {
      helper?.send({ type: "open_picker" });
    },
    resync: () => syncAll(),
  };
  Zotero.BibCiTeXQuickCite = api;

  try {
    prefPaneId = await Zotero.PreferencePanes.register({
      pluginID: id,
      src: `${rootURI}content/prefs.xhtml`,
      label: "BibCiTeX 快捷引用",
    });
  } catch (err) {
    Zotero.logError(err);
  }

  for (const win of Zotero.getMainWindows()) {
    attachWindow(win);
  }

  try {
    await helper.start();
    const cfg = loadConfig();
    helper.send({
      type: "set_config",
      hotkey: cfg.hotkey,
      scope: cfg.scope,
      format: cfg.format,
      mode: cfg.mode,
    });
    await syncAll();
    notifierId = registerZoteroNotifier((delta) => {
      helper?.send(delta as unknown as Record<string, unknown>);
    });
  } catch (err) {
    Zotero.logError(err);
    showZoteroNotice("BibCiTeX 快捷引用启动失败", String(err));
  }
}

function onMainWindowLoad({ window }: { window: any }): void {
  attachWindow(window);
}

function onMainWindowUnload({ window }: { window: any }): void {
  detachWindow(window);
}

async function shutdown(): Promise<void> {
  if (notifierId) {
    Zotero.Notifier.unregisterObserver(notifierId);
    notifierId = null;
  }
  for (const win of Array.from(windowCleanups.keys())) {
    detachWindow(win);
  }
  if (prefPaneId) {
    try {
      Zotero.PreferencePanes.unregister(prefPaneId);
    } catch {
      // Ignore unregister errors on shutdown.
    }
    prefPaneId = null;
  }
  if (helper) {
    await helper.stop();
    helper = null;
  }
  delete Zotero.BibCiTeXQuickCite;
}

function uninstall(): void {
  // Profile data directory cleanup is optional so reinstall preserves binaries cleanly.
}

// Expose lifecycle hooks on the Zotero bootstrap sandbox global scope.
Object.assign(globalThis, {
  install,
  startup,
  shutdown,
  uninstall,
  onMainWindowLoad,
  onMainWindowUnload,
});
