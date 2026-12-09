//! Typed NDJSON messages shared between the Zotero plugin, Rust helper, and picker WebView.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryRecord {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub is_user_library: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionRecord {
    pub id: i64,
    pub library_id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemRecord {
    pub id: i64,
    pub library_id: i64,
    #[serde(default)]
    pub citation_key: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub year: String,
    #[serde(default)]
    pub item_type: String,
    #[serde(default)]
    pub collection_ids: Vec<i64>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SearchScope {
    #[default]
    All,
    Current,
    Library {
        #[serde(rename = "libraryId")]
        library_id: i64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickerPrefs {
    #[serde(default)]
    pub scope: SearchScope,
    #[serde(default = "default_format")]
    pub format: String,
    #[serde(default = "default_mode")]
    pub mode: String,
}

impl Default for PickerPrefs {
    fn default() -> Self {
        Self {
            scope: SearchScope::All,
            format: default_format(),
            mode: default_mode(),
        }
    }
}

fn default_format() -> String {
    "cite".to_string()
}

fn default_mode() -> String {
    "merged".to_string()
}

/// Messages sent from the Zotero plugin to the native helper over stdin (NDJSON).
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostCommand {
    #[serde(rename_all = "camelCase")]
    SyncSnapshot {
        #[serde(default)]
        libraries: Vec<LibraryRecord>,
        current_library_id: Option<i64>,
        #[serde(default)]
        collections: Vec<CollectionRecord>,
        #[serde(default)]
        items: Vec<ItemRecord>,
    },
    #[serde(rename_all = "camelCase")]
    SyncDelta {
        #[serde(default)]
        upsert_libraries: Vec<LibraryRecord>,
        #[serde(default)]
        remove_library_ids: Vec<i64>,
        #[serde(default)]
        upsert_collections: Vec<CollectionRecord>,
        #[serde(default)]
        remove_collection_ids: Vec<i64>,
        #[serde(default)]
        upsert_items: Vec<ItemRecord>,
        #[serde(default)]
        remove_item_ids: Vec<i64>,
    },
    #[serde(rename_all = "camelCase")]
    SetCurrentLibrary {
        library_id: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    SetConfig {
        hotkey: Option<String>,
        scope: Option<SearchScope>,
        format: Option<String>,
        mode: Option<String>,
    },
    CheckPermissions,
    OpenPicker,
    Shutdown,
}

/// Events sent from the native helper to the Zotero plugin over stdout (NDJSON).
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HelperEvent {
    #[serde(rename_all = "camelCase")]
    Ready {
        accessibility_trusted: bool,
        hotkey: String,
        hotkey_registered: bool,
        hotkey_error: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Permissions { accessibility_trusted: bool },
    #[serde(rename_all = "camelCase")]
    HotkeyStatus {
        hotkey: String,
        registered: bool,
        error: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    PrefsChanged {
        scope: SearchScope,
        format: String,
        mode: String,
    },
    #[serde(rename_all = "camelCase")]
    PasteResult {
        ok: bool,
        text: String,
        reason: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Error { message: String },
}

/// Messages sent from the WKWebView picker UI to the Rust helper.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiRequest {
    #[serde(rename_all = "camelCase")]
    Search {
        request_id: u64,
        #[serde(default)]
        query: String,
        scope: Option<SearchScope>,
        collection_id: Option<i64>,
        tag: Option<String>,
        #[serde(default = "default_limit")]
        limit: usize,
    },
    #[serde(rename_all = "camelCase")]
    UpdatePrefs {
        scope: Option<SearchScope>,
        format: Option<String>,
        mode: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Confirm {
        item_ids: Vec<i64>,
        format: String,
        mode: String,
    },
    Cancel,
    #[serde(rename_all = "camelCase")]
    CopyFallback {
        text: String,
    },
}

fn default_limit() -> usize {
    80
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatOption {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionFacet {
    pub id: i64,
    pub library_id: i64,
    pub name: String,
    pub path: String,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagFacet {
    pub name: String,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub id: i64,
    pub library_id: i64,
    pub library_name: String,
    pub citation_key: String,
    pub title: String,
    pub authors: Vec<String>,
    pub year: String,
    pub item_type: String,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub request_id: u64,
    pub total_matches: usize,
    pub total_in_scope: usize,
    pub hits: Vec<SearchHit>,
    pub libraries: Vec<LibraryRecord>,
    pub current_library_id: Option<i64>,
    pub collections: Vec<CollectionFacet>,
    pub tags: Vec<TagFacet>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingKeyItem {
    pub id: i64,
    pub title: String,
    pub authors: Vec<String>,
    pub year: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiPush {
    #[serde(rename_all = "camelCase")]
    Opened {
        target_app: Option<String>,
        accessibility_trusted: bool,
        prefs: PickerPrefs,
        formats: Vec<FormatOption>,
        initial: SearchResponse,
    },
    #[serde(rename_all = "camelCase")]
    SearchResult { response: SearchResponse },
    #[serde(rename_all = "camelCase")]
    MissingKeys { missing: Vec<MissingKeyItem> },
    #[serde(rename_all = "camelCase")]
    PasteFailed { reason: String, text: String },
}
