interface LibraryRecord {
  id: number;
  name: string;
  isUserLibrary: boolean;
}

interface CollectionFacet {
  id: number;
  libraryId: number;
  name: string;
  path: string;
  count: number;
}

interface TagFacet {
  name: string;
  count: number;
}

interface SearchHit {
  id: number;
  libraryId: number;
  libraryName: string;
  citationKey: string;
  title: string;
  authors: string[];
  year: string;
  itemType: string;
  tags: string[];
  collections: string[];
}

type SearchScope =
  | { kind: "all" }
  | { kind: "current" }
  | { kind: "library"; libraryId: number };

interface PickerPrefs {
  scope: SearchScope;
  format: string;
  mode: string;
}

interface FormatOption {
  id: string;
  label: string;
}

interface SearchResponse {
  requestId: number;
  totalMatches: number;
  totalInScope: number;
  hits: SearchHit[];
  libraries: LibraryRecord[];
  currentLibraryId: number | null;
  collections: CollectionFacet[];
  tags: TagFacet[];
}

interface MissingKeyItem {
  id: number;
  title: string;
  authors: string[];
  year: string;
}

type UiPush =
  | {
      type: "opened";
      targetApp: string | null;
      accessibilityTrusted: boolean;
      prefs: PickerPrefs;
      formats: FormatOption[];
      initial: SearchResponse;
    }
  | { type: "search_result"; response: SearchResponse }
  | { type: "missing_keys"; missing: MissingKeyItem[] }
  | { type: "paste_failed"; reason: string; text: string };

declare global {
  interface Window {
    webkit?: {
      messageHandlers?: {
        bibcitex?: {
          postMessage(msg: string): void;
        };
      };
    };
    __bibcitexReceive?: (msg: UiPush) => void;
  }
}

const queryInput = document.getElementById("query-input") as HTMLInputElement;
const targetPill = document.getElementById("target-pill") as HTMLSpanElement;
const scopeSelect = document.getElementById("scope-select") as HTMLSelectElement;
const collectionSelect = document.getElementById("collection-select") as HTMLSelectElement;
const tagSelect = document.getElementById("tag-select") as HTMLSelectElement;
const formatSelect = document.getElementById("format-select") as HTMLSelectElement;
const modeToggle = document.getElementById("mode-toggle") as HTMLButtonElement;
const permissionBanner = document.getElementById("permission-banner") as HTMLDivElement;
const alertBanner = document.getElementById("alert-banner") as HTMLDivElement;
const alertBody = document.getElementById("alert-body") as HTMLDivElement;
const alertActions = document.getElementById("alert-actions") as HTMLDivElement;
const selectionBar = document.getElementById("selection-bar") as HTMLDivElement;
const resultsEl = document.getElementById("results") as HTMLElement;
const statusText = document.getElementById("status-text") as HTMLDivElement;

let nextRequestId = 1;
let latestAppliedRequestId = 0;
let currentScope: SearchScope = { kind: "all" };
let currentCollectionId: number | null = null;
let currentTag = "";
let currentFormat = "cite";
let currentMode: "merged" | "individual" = "merged";
let hits: SearchHit[] = [];
let activeIndex = 0;
const selectedMap = new Map<number, SearchHit>();
let showLibraryBadge = false;

function post(payload: Record<string, unknown>): void {
  window.webkit?.messageHandlers?.bibcitex?.postMessage(JSON.stringify(payload));
}

function encodeScope(scope: SearchScope): string {
  if (scope.kind === "all") return "all";
  if (scope.kind === "current") return "current";
  return `lib:${scope.libraryId}`;
}

function decodeScope(value: string): SearchScope {
  if (value === "all") return { kind: "all" };
  if (value === "current") return { kind: "current" };
  if (value.startsWith("lib:")) {
    const id = Number(value.slice(4));
    if (Number.isFinite(id)) {
      return { kind: "library", libraryId: id };
    }
  }
  return { kind: "all" };
}

function clearAlert(): void {
  alertBanner.hidden = true;
  alertBody.innerHTML = "";
  alertActions.innerHTML = "";
}

function showMissingKeysAlert(missing: MissingKeyItem[]): void {
  alertBanner.hidden = false;
  const names = missing
    .map((m) => {
      const title = m.title || "(无标题)";
      const suffix = m.year ? ` (${m.year})` : "";
      return `「${title}${suffix}」`;
    })
    .join("、");
  alertBody.textContent = `所选条目缺少 Citation Key，已暂停插入：${names}`;
  alertActions.innerHTML = "";

  const missingIds = new Set(missing.map((m) => m.id));
  if (selectedMap.size > 0) {
    const removeBtn = document.createElement("button");
    removeBtn.type = "button";
    removeBtn.className = "mini-btn";
    removeBtn.textContent = "移除缺失条目";
    removeBtn.onclick = () => {
      for (const id of missingIds) {
        selectedMap.delete(id);
      }
      clearAlert();
      renderSelectionBar();
      renderResults();
    };
    alertActions.appendChild(removeBtn);
  }
}

function showPasteFailedAlert(reason: string, text: string): void {
  alertBanner.hidden = false;
  alertBody.innerHTML = "";
  const msg = document.createElement("div");
  msg.textContent = `自动粘贴失败：${reason}。引用文本已保留在剪贴板，可切回编辑器按 ⌘V 手动粘贴：`;
  const code = document.createElement("code");
  code.textContent = text;
  alertBody.appendChild(msg);
  alertBody.appendChild(code);

  alertActions.innerHTML = "";
  const copyBtn = document.createElement("button");
  copyBtn.type = "button";
  copyBtn.className = "mini-btn";
  copyBtn.textContent = "重新复制";
  copyBtn.onclick = () => post({ type: "copy_fallback", text });
  alertActions.appendChild(copyBtn);

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "mini-btn";
  closeBtn.textContent = "关闭";
  closeBtn.onclick = () => post({ type: "cancel" });
  alertActions.appendChild(closeBtn);
}

function renderScopeOptions(
  libraries: LibraryRecord[],
  currentLibraryId: number | null,
): void {
  const prev = encodeScope(currentScope);
  scopeSelect.innerHTML = "";

  const allOpt = document.createElement("option");
  allOpt.value = "all";
  allOpt.textContent = "全部文献库";
  scopeSelect.appendChild(allOpt);

  const curLib = libraries.find((l) => l.id === currentLibraryId);
  const curOpt = document.createElement("option");
  curOpt.value = "current";
  curOpt.textContent = curLib ? `当前库 (${curLib.name})` : "当前库";
  scopeSelect.appendChild(curOpt);

  for (const lib of libraries) {
    const opt = document.createElement("option");
    opt.value = `lib:${lib.id}`;
    opt.textContent = lib.name;
    scopeSelect.appendChild(opt);
  }

  scopeSelect.value = prev;
  if (scopeSelect.value !== prev) {
    scopeSelect.value = "all";
    currentScope = { kind: "all" };
  }
  showLibraryBadge = currentScope.kind === "all" && libraries.length > 1;
}

function renderFacets(collections: CollectionFacet[], tags: TagFacet[]): void {
  const prevCol = currentCollectionId != null ? String(currentCollectionId) : "";
  collectionSelect.innerHTML = "";
  const allCol = document.createElement("option");
  allCol.value = "";
  allCol.textContent = "全部分类";
  collectionSelect.appendChild(allCol);

  for (const col of collections) {
    const opt = document.createElement("option");
    opt.value = String(col.id);
    opt.textContent = `${col.path} (${col.count})`;
    collectionSelect.appendChild(opt);
  }
  collectionSelect.value = prevCol;
  if (collectionSelect.value !== prevCol) {
    currentCollectionId = null;
    collectionSelect.value = "";
  }

  const prevTag = currentTag;
  tagSelect.innerHTML = "";
  const allTag = document.createElement("option");
  allTag.value = "";
  allTag.textContent = "全部标签";
  tagSelect.appendChild(allTag);

  for (const t of tags) {
    const opt = document.createElement("option");
    opt.value = t.name;
    opt.textContent = `#${t.name} (${t.count})`;
    tagSelect.appendChild(opt);
  }
  tagSelect.value = prevTag;
  if (tagSelect.value !== prevTag) {
    currentTag = "";
    tagSelect.value = "";
  }
}

function renderModeButton(): void {
  modeToggle.textContent = currentMode === "individual" ? "逐项" : "合并";
}

function renderSelectionBar(): void {
  if (selectedMap.size === 0) {
    selectionBar.hidden = true;
    selectionBar.innerHTML = "";
    return;
  }
  selectionBar.hidden = false;
  selectionBar.innerHTML = "";
  for (const item of selectedMap.values()) {
    const chip = document.createElement("span");
    const hasKey = item.citationKey.trim().length > 0;
    chip.className = hasKey ? "chip" : "chip missing";
    const label = document.createElement("span");
    label.textContent = hasKey ? item.citationKey : `${item.title.slice(0, 16)} (无键)`;
    const remove = document.createElement("button");
    remove.type = "button";
    remove.textContent = "×";
    remove.title = "移除";
    remove.onclick = (e) => {
      e.stopPropagation();
      selectedMap.delete(item.id);
      clearAlert();
      renderSelectionBar();
      renderResults();
    };
    chip.appendChild(label);
    chip.appendChild(remove);
    selectionBar.appendChild(chip);
  }
}

function renderResults(): void {
  resultsEl.innerHTML = "";
  if (hits.length === 0) {
    const empty = document.createElement("div");
    empty.className = "empty";
    empty.textContent = "未找到匹配的 Zotero 文献条目";
    resultsEl.appendChild(empty);
    return;
  }

  if (activeIndex >= hits.length) activeIndex = hits.length - 1;
  if (activeIndex < 0) activeIndex = 0;

  hits.forEach((item, index) => {
    const row = document.createElement("div");
    const isSelected = selectedMap.has(item.id);
    row.className = `row${index === activeIndex ? " active" : ""}${isSelected ? " selected" : ""}`;
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(isSelected));
    row.dataset.index = String(index);

    const check = document.createElement("span");
    check.className = "check";
    check.textContent = isSelected ? "✓" : "";
    check.onclick = (e) => {
      e.stopPropagation();
      toggleSelect(item);
    };

    const main = document.createElement("div");
    main.className = "row-main";

    const title = document.createElement("div");
    title.className = "row-title";
    title.textContent = item.title || "(无标题)";

    const meta = document.createElement("div");
    meta.className = "row-meta";

    const authorStr =
      item.authors.length > 2
        ? `${item.authors[0]} 等`
        : item.authors.join(", ") || "未知作者";
    const metaText = document.createElement("span");
    metaText.textContent = item.year ? `${authorStr} · ${item.year}` : authorStr;
    meta.appendChild(metaText);

    if (showLibraryBadge && item.libraryName) {
      const lib = document.createElement("span");
      lib.className = "lib-badge";
      lib.textContent = item.libraryName;
      meta.appendChild(lib);
    }

    main.appendChild(title);
    main.appendChild(meta);

    const keyBadge = document.createElement("span");
    const hasKey = item.citationKey.trim().length > 0;
    keyBadge.className = hasKey ? "key-badge" : "key-badge missing";
    keyBadge.textContent = hasKey ? item.citationKey : "无引用键";

    row.appendChild(check);
    row.appendChild(main);
    row.appendChild(keyBadge);

    row.onclick = () => {
      activeIndex = index;
      renderResults();
      queryInput.focus();
    };
    row.ondblclick = () => {
      activeIndex = index;
      confirmSelection();
    };

    resultsEl.appendChild(row);
  });

  const activeRow = resultsEl.querySelector<HTMLElement>(".row.active");
  activeRow?.scrollIntoView({ block: "nearest" });
}

function toggleSelect(item: SearchHit): void {
  if (selectedMap.has(item.id)) {
    selectedMap.delete(item.id);
  } else {
    selectedMap.set(item.id, item);
  }
  clearAlert();
  renderSelectionBar();
  renderResults();
}

function triggerSearch(): void {
  const requestId = ++nextRequestId;
  post({
    type: "search",
    requestId,
    query: queryInput.value,
    scope: currentScope,
    collectionId: currentCollectionId,
    tag: currentTag || null,
    limit: 80,
  });
}

function syncPrefs(): void {
  post({
    type: "update_prefs",
    scope: currentScope,
    format: currentFormat,
    mode: currentMode,
  });
}

function confirmSelection(): void {
  clearAlert();
  let ids: number[];
  if (selectedMap.size > 0) {
    ids = Array.from(selectedMap.keys());
  } else if (hits[activeIndex]) {
    ids = [hits[activeIndex].id];
  } else {
    return;
  }

  post({
    type: "confirm",
    itemIds: ids,
    format: currentFormat,
    mode: currentMode,
  });
}

function applySearchResponse(response: SearchResponse): void {
  if (response.requestId !== 0 && response.requestId < latestAppliedRequestId) {
    return;
  }
  latestAppliedRequestId = response.requestId;
  hits = response.hits;
  activeIndex = 0;

  renderScopeOptions(response.libraries, response.currentLibraryId);
  renderFacets(response.collections, response.tags);
  renderResults();

  const selectedSuffix = selectedMap.size > 0 ? ` · 已选 ${selectedMap.size}` : "";
  statusText.textContent = `${response.totalMatches} / ${response.totalInScope} 条${selectedSuffix}`;
}

window.__bibcitexReceive = (msg: UiPush) => {
  switch (msg.type) {
    case "opened": {
      clearAlert();
      selectedMap.clear();
      currentCollectionId = null;
      currentTag = "";
      queryInput.value = "";
      latestAppliedRequestId = 0;

      currentScope = msg.prefs.scope;
      currentFormat = msg.prefs.format || "cite";
      currentMode = msg.prefs.mode === "individual" ? "individual" : "merged";

      formatSelect.innerHTML = "";
      for (const fmt of msg.formats) {
        const opt = document.createElement("option");
        opt.value = fmt.id;
        opt.textContent = fmt.label;
        formatSelect.appendChild(opt);
      }
      formatSelect.value = currentFormat;
      renderModeButton();

      if (msg.targetApp) {
        targetPill.textContent = `→ ${msg.targetApp}`;
        targetPill.hidden = false;
      } else {
        targetPill.hidden = true;
      }
      permissionBanner.hidden = msg.accessibilityTrusted;

      renderSelectionBar();
      applySearchResponse(msg.initial);
      queryInput.focus();
      break;
    }
    case "search_result":
      applySearchResponse(msg.response);
      break;
    case "missing_keys":
      showMissingKeysAlert(msg.missing);
      break;
    case "paste_failed":
      showPasteFailedAlert(msg.reason, msg.text);
      break;
  }
};

queryInput.addEventListener("input", () => {
  clearAlert();
  triggerSearch();
});

scopeSelect.addEventListener("change", () => {
  currentScope = decodeScope(scopeSelect.value);
  currentCollectionId = null;
  currentTag = "";
  syncPrefs();
  triggerSearch();
  queryInput.focus();
});

collectionSelect.addEventListener("change", () => {
  currentCollectionId = collectionSelect.value ? Number(collectionSelect.value) : null;
  triggerSearch();
  queryInput.focus();
});

tagSelect.addEventListener("change", () => {
  currentTag = tagSelect.value;
  triggerSearch();
  queryInput.focus();
});

formatSelect.addEventListener("change", () => {
  currentFormat = formatSelect.value;
  syncPrefs();
  queryInput.focus();
});

modeToggle.addEventListener("click", () => {
  currentMode = currentMode === "individual" ? "merged" : "individual";
  renderModeButton();
  syncPrefs();
  queryInput.focus();
});

document.addEventListener("keydown", (e) => {
  if (e.isComposing) return;

  if (e.key === "Escape") {
    e.preventDefault();
    post({ type: "cancel" });
    return;
  }

  if (e.key === "ArrowDown") {
    e.preventDefault();
    if (hits.length > 0) {
      activeIndex = (activeIndex + 1) % hits.length;
      renderResults();
    }
    return;
  }

  if (e.key === "ArrowUp") {
    e.preventDefault();
    if (hits.length > 0) {
      activeIndex = (activeIndex - 1 + hits.length) % hits.length;
      renderResults();
    }
    return;
  }

  if (e.key === "Tab") {
    e.preventDefault();
    if (hits[activeIndex]) {
      toggleSelect(hits[activeIndex]);
    }
    return;
  }

  if (e.key === "Enter") {
    e.preventDefault();
    confirmSelection();
  }
});
