export type SearchScope =
  | { kind: "all" }
  | { kind: "current" }
  | { kind: "library"; libraryId: number };

export interface PluginConfig {
  hotkey: string;
  scope: SearchScope;
  format: string;
  mode: "merged" | "individual";
}

const PREF_PREFIX = "extensions.bibcitex-quickcite.";

export const DEFAULT_CONFIG: PluginConfig = {
  hotkey: "Option+Shift+C",
  scope: { kind: "all" },
  format: "cite",
  mode: "merged",
};

function getPref<T>(key: string, fallback: T): T {
  try {
    const val = Zotero.Prefs.get(PREF_PREFIX + key, true);
    if (val === undefined || val === null || val === "") {
      return fallback;
    }
    return val as T;
  } catch {
    return fallback;
  }
}

function setPref(key: string, value: string): void {
  Zotero.Prefs.set(PREF_PREFIX + key, value, true);
}

export function loadConfig(): PluginConfig {
  const hotkey = String(getPref("hotkey", DEFAULT_CONFIG.hotkey)).trim() || DEFAULT_CONFIG.hotkey;
  const format = String(getPref("format", DEFAULT_CONFIG.format)).trim() || DEFAULT_CONFIG.format;
  const rawMode = String(getPref("mode", DEFAULT_CONFIG.mode));
  const mode: "merged" | "individual" = rawMode === "individual" ? "individual" : "merged";

  let scope: SearchScope = DEFAULT_CONFIG.scope;
  try {
    const rawScope = getPref("scope", "");
    if (typeof rawScope === "string" && rawScope) {
      const parsed = JSON.parse(rawScope);
      if (parsed && (parsed.kind === "all" || parsed.kind === "current")) {
        scope = parsed;
      } else if (parsed && parsed.kind === "library" && typeof parsed.libraryId === "number") {
        scope = { kind: "library", libraryId: parsed.libraryId };
      }
    }
  } catch {
    scope = DEFAULT_CONFIG.scope;
  }

  return { hotkey, scope, format, mode };
}

export function saveConfig(partial: Partial<PluginConfig>): PluginConfig {
  const current = loadConfig();
  const next: PluginConfig = {
    hotkey: partial.hotkey !== undefined ? partial.hotkey.trim() || DEFAULT_CONFIG.hotkey : current.hotkey,
    scope: partial.scope !== undefined ? partial.scope : current.scope,
    format: partial.format !== undefined ? partial.format : current.format,
    mode: partial.mode !== undefined ? partial.mode : current.mode,
  };
  setPref("hotkey", next.hotkey);
  setPref("scope", JSON.stringify(next.scope));
  setPref("format", next.format);
  setPref("mode", next.mode);
  return next;
}
