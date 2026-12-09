export interface LibraryRecord {
  id: number;
  name: string;
  isUserLibrary: boolean;
}

export interface CollectionRecord {
  id: number;
  libraryId: number;
  parentId: number | null;
  name: string;
}

export interface ItemRecord {
  id: number;
  libraryId: number;
  citationKey: string;
  title: string;
  authors: string[];
  year: string;
  itemType: string;
  collectionIds: number[];
  tags: string[];
}

export interface SyncSnapshotPayload {
  type: "sync_snapshot";
  libraries: LibraryRecord[];
  currentLibraryId: number | null;
  collections: CollectionRecord[];
  items: ItemRecord[];
}

export interface SyncDeltaPayload {
  type: "sync_delta";
  upsertLibraries: LibraryRecord[];
  removeLibraryIds: number[];
  upsertCollections: CollectionRecord[];
  removeCollectionIds: number[];
  upsertItems: ItemRecord[];
  removeItemIds: number[];
}

function extractYear(item: any): string {
  try {
    const year = String(item.getField("year") || "").trim();
    if (/^\d{4}/.test(year)) {
      return year.slice(0, 4);
    }
    const date = String(item.getField("date") || "");
    const match = date.match(/\b(\d{4})\b/);
    return match ? match[1] : "";
  } catch {
    return "";
  }
}

function readCitationKey(item: any): string {
  try {
    const nativeKey = String(item.getField("citationKey") || "").trim();
    if (nativeKey) return nativeKey;
  } catch {
    // Field unavailable on non-citation-key item types.
  }
  return "";
}

export function serializeItem(item: any): ItemRecord | null {
  if (!item || !item.isRegularItem?.() || item.deleted) {
    return null;
  }

  const creators: any[] = item.getCreators?.() || [];
  const authors = creators
    .map((c: any) => {
      if (c.lastName) {
        return c.firstName ? `${c.lastName}, ${c.firstName}` : String(c.lastName);
      }
      return String(c.name || "").trim();
    })
    .filter(Boolean);

  const tags: string[] = (item.getTags?.() || [])
    .map((t: any) => String(t?.tag || "").trim())
    .filter(Boolean);

  const collectionIds: number[] = (item.getCollections?.() || []).map(Number);

  return {
    id: Number(item.id),
    libraryId: Number(item.libraryID),
    citationKey: readCitationKey(item),
    title: String(item.getField("title") || "").trim(),
    authors,
    year: extractYear(item),
    itemType: String(Zotero.ItemTypes.getName(item.itemTypeID) || ""),
    collectionIds,
    tags,
  };
}

export function serializeCollection(col: any): CollectionRecord | null {
  if (!col || col.deleted) return null;
  return {
    id: Number(col.id),
    libraryId: Number(col.libraryID),
    parentId: col.parentID ? Number(col.parentID) : null,
    name: String(col.name || "").trim(),
  };
}

export function getActiveLibraryId(): number | null {
  try {
    const pane = Zotero.getActiveZoteroPane?.();
    const selected = pane?.getSelectedLibraryID?.();
    if (typeof selected === "number" && Number.isFinite(selected)) {
      return selected;
    }
  } catch {
    // Fall back to user library.
  }
  return typeof Zotero.Libraries?.userLibraryID === "number"
    ? Zotero.Libraries.userLibraryID
    : null;
}

export async function buildFullSnapshot(): Promise<SyncSnapshotPayload> {
  const libs: any[] = Zotero.Libraries.getAll() || [];
  const libraries: LibraryRecord[] = [];
  const collections: CollectionRecord[] = [];
  const items: ItemRecord[] = [];

  for (const lib of libs) {
    if (lib.libraryType === "feed") continue;
    const libraryId = Number(lib.libraryID);
    libraries.push({
      id: libraryId,
      name: String(lib.name || `Library ${libraryId}`),
      isUserLibrary: lib.libraryType === "user",
    });

    const libCols: any[] = Zotero.Collections.getByLibrary(libraryId, true) || [];
    for (const col of libCols) {
      const serialized = serializeCollection(col);
      if (serialized) collections.push(serialized);
    }

    const libItems: any[] = await Zotero.Items.getAll(libraryId, true, false);
    for (const item of libItems) {
      const serialized = serializeItem(item);
      if (serialized) items.push(serialized);
    }
  }

  return {
    type: "sync_snapshot",
    libraries,
    currentLibraryId: getActiveLibraryId(),
    collections,
    items,
  };
}

export function registerZoteroNotifier(
  onDelta: (delta: SyncDeltaPayload) => void,
): string {
  const observer = {
    notify: async (event: string, type: string, ids: Array<number | string>) => {
      const upsertItems: ItemRecord[] = [];
      const removeItemIds: number[] = [];
      const upsertCollections: CollectionRecord[] = [];
      const removeCollectionIds: number[] = [];

      if (type === "item") {
        if (event === "delete" || event === "trash") {
          for (const rawId of ids) {
            const id = Number(rawId);
            if (Number.isFinite(id)) removeItemIds.push(id);
          }
        } else if (event === "add" || event === "modify" || event === "refresh") {
          const loaded: any[] = await Zotero.Items.getAsync(ids);
          for (const item of loaded) {
            const serialized = serializeItem(item);
            if (serialized) {
              upsertItems.push(serialized);
            } else if (item?.id) {
              removeItemIds.push(Number(item.id));
            }
          }
        }
      } else if (type === "collection") {
        if (event === "delete") {
          for (const rawId of ids) {
            const id = Number(rawId);
            if (Number.isFinite(id)) removeCollectionIds.push(id);
          }
        } else if (event === "add" || event === "modify") {
          for (const rawId of ids) {
            const col = Zotero.Collections.get(Number(rawId));
            const serialized = serializeCollection(col);
            if (serialized) upsertCollections.push(serialized);
          }
        }
      } else if (type === "collection-item") {
        const affectedItemIds = new Set<number>();
        for (const pair of ids) {
          const parts = String(pair).split("-");
          const itemId = Number(parts[1]);
          if (Number.isFinite(itemId)) affectedItemIds.add(itemId);
        }
        if (affectedItemIds.size > 0) {
          const loaded: any[] = await Zotero.Items.getAsync(Array.from(affectedItemIds));
          for (const item of loaded) {
            const serialized = serializeItem(item);
            if (serialized) upsertItems.push(serialized);
          }
        }
      }

      if (
        upsertItems.length > 0 ||
        removeItemIds.length > 0 ||
        upsertCollections.length > 0 ||
        removeCollectionIds.length > 0
      ) {
        onDelta({
          type: "sync_delta",
          upsertLibraries: [],
          removeLibraryIds: [],
          upsertCollections,
          removeCollectionIds,
          upsertItems,
          removeItemIds,
        });
      }
    },
  };

  return Zotero.Notifier.registerObserver(
    observer,
    ["item", "collection", "collection-item"],
    "bibcitex-quickcite",
  );
}
