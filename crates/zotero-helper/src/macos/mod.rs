//! macOS runtime: `NSApplication` accessory event loop, global hotkey, `NSPanel`, and `xpaste`.

pub mod hotkey;
pub mod panel;

use crate::citation::{self, CitationBuild};
use crate::protocol::{HelperEvent, HostCommand, PickerPrefs, UiPush, UiRequest};
use crate::search;
use crate::store::ZoteroStore;
use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use std::cell::RefCell;
use std::io::{self, BufRead, Write};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;

const DEFAULT_HOTKEY: &str = "Option+Shift+C";

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

pub fn is_accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

fn emit_event(stdout_lock: &Arc<Mutex<()>>, event: &HelperEvent) {
    let Ok(line) = serde_json::to_string(event) else {
        return;
    };
    if let Ok(_guard) = stdout_lock.lock() {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

struct SharedState {
    store: ZoteroStore,
    prefs: PickerPrefs,
    hotkey_spec: String,
    last_target_app: Option<String>,
}

impl SharedState {
    fn new() -> Self {
        Self {
            store: ZoteroStore::default(),
            prefs: PickerPrefs::default(),
            hotkey_spec: DEFAULT_HOTKEY.to_string(),
            last_target_app: None,
        }
    }
}

thread_local! {
    static MAIN_CTX: RefCell<Option<Rc<MainContext>>> = const { RefCell::new(None) };
}

struct MainContext {
    panel: panel::PickerPanel,
    hotkey: RefCell<hotkey::GlobalHotkey>,
    state: Arc<Mutex<SharedState>>,
    stdout_lock: Arc<Mutex<()>>,
    suppress_resign: RefCell<bool>,
}

impl MainContext {
    fn open_picker(&self) {
        let target_app = xpaste::capture_paste_target().ok().flatten();
        let accessibility_trusted = is_accessibility_trusted();
        let opened = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.last_target_app = target_app.clone();
            let initial =
                search::execute_search(&guard.store, 0, "", &guard.prefs.scope, None, None, 80);
            UiPush::Opened {
                target_app,
                accessibility_trusted,
                prefs: guard.prefs.clone(),
                formats: citation::format_options(),
                initial,
            }
        };

        if let Ok(json) = serde_json::to_string(&opened) {
            self.panel.show();
            self.panel.push_json(&json);
        }
    }

    fn hide_picker(&self) {
        *self.suppress_resign.borrow_mut() = true;
        self.panel.hide();
        *self.suppress_resign.borrow_mut() = false;
    }

    fn handle_ui_message(&self, raw: String) {
        let req: UiRequest = match serde_json::from_str(&raw) {
            Ok(req) => req,
            Err(err) => {
                emit_event(
                    &self.stdout_lock,
                    &HelperEvent::Error {
                        message: format!("Invalid WebView message: {err}"),
                    },
                );
                return;
            }
        };

        match req {
            UiRequest::Search {
                request_id,
                query,
                scope,
                collection_id,
                tag,
                limit,
            } => {
                let response = {
                    let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    let active_scope = scope.as_ref().unwrap_or(&guard.prefs.scope);
                    search::execute_search(
                        &guard.store,
                        request_id,
                        &query,
                        active_scope,
                        collection_id,
                        tag.as_deref(),
                        limit,
                    )
                };
                if let Ok(json) = serde_json::to_string(&UiPush::SearchResult { response }) {
                    self.panel.push_json(&json);
                }
            }
            UiRequest::UpdatePrefs {
                scope,
                format,
                mode,
            } => {
                let updated = {
                    let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(scope) = scope {
                        guard.prefs.scope = scope;
                    }
                    if let Some(format) = format {
                        guard.prefs.format = format;
                    }
                    if let Some(mode) = mode {
                        guard.prefs.mode = mode;
                    }
                    guard.prefs.clone()
                };
                emit_event(
                    &self.stdout_lock,
                    &HelperEvent::PrefsChanged {
                        scope: updated.scope,
                        format: updated.format,
                        mode: updated.mode,
                    },
                );
            }
            UiRequest::Confirm {
                item_ids,
                format,
                mode,
            } => {
                let built = {
                    let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    guard.prefs.format = format.clone();
                    guard.prefs.mode = mode.clone();
                    citation::build_citation(&guard.store, &item_ids, &format, &mode)
                };

                match built {
                    CitationBuild::MissingKeys(missing) => {
                        if let Ok(json) = serde_json::to_string(&UiPush::MissingKeys { missing }) {
                            self.panel.push_json(&json);
                        }
                    }
                    CitationBuild::Ready(text) => {
                        if text.is_empty() {
                            self.hide_picker();
                            return;
                        }
                        self.hide_picker();
                        let stdout_lock = Arc::clone(&self.stdout_lock);
                        thread::spawn(move || {
                            match xpaste::paste(&text) {
                                Ok(()) => {
                                    emit_event(
                                        &stdout_lock,
                                        &HelperEvent::PasteResult {
                                            ok: true,
                                            text,
                                            reason: None,
                                        },
                                    );
                                }
                                Err(reason) => {
                                    // Ensure generated citation remains on clipboard for manual paste.
                                    let _ = xpaste::copy(&text);
                                    emit_event(
                                        &stdout_lock,
                                        &HelperEvent::PasteResult {
                                            ok: false,
                                            text: text.clone(),
                                            reason: Some(reason.clone()),
                                        },
                                    );
                                    DispatchQueue::main().exec_async(move || {
                                        with_main_ctx(|ctx| {
                                            ctx.panel.show();
                                            if let Ok(json) =
                                                serde_json::to_string(&UiPush::PasteFailed {
                                                    reason,
                                                    text,
                                                })
                                            {
                                                ctx.panel.push_json(&json);
                                            }
                                        });
                                    });
                                }
                            }
                        });
                    }
                }
            }
            UiRequest::Cancel => {
                self.hide_picker();
            }
            UiRequest::CopyFallback { text } => {
                let _ = xpaste::copy(&text);
            }
        }
    }

    fn handle_host_command(&self, cmd: HostCommand) {
        match cmd {
            HostCommand::SyncSnapshot {
                libraries,
                current_library_id,
                collections,
                items,
            } => {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .store
                    .apply_snapshot(libraries, current_library_id, collections, items);
            }
            HostCommand::SyncDelta {
                upsert_libraries,
                remove_library_ids,
                upsert_collections,
                remove_collection_ids,
                upsert_items,
                remove_item_ids,
            } => {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.store.apply_delta(
                    upsert_libraries,
                    remove_library_ids,
                    upsert_collections,
                    remove_collection_ids,
                    upsert_items,
                    remove_item_ids,
                );
            }
            HostCommand::SetCurrentLibrary { library_id } => {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.store.set_current_library(library_id);
            }
            HostCommand::SetConfig {
                hotkey,
                scope,
                format,
                mode,
            } => {
                {
                    let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(scope) = scope {
                        guard.prefs.scope = scope;
                    }
                    if let Some(format) = format {
                        guard.prefs.format = format;
                    }
                    if let Some(mode) = mode {
                        guard.prefs.mode = mode;
                    }
                }
                if let Some(spec) = hotkey {
                    let result = self.hotkey.borrow_mut().register(&spec);
                    let (registered, error) = match result {
                        Ok(()) => {
                            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                            guard.hotkey_spec = spec.clone();
                            (true, None)
                        }
                        Err(err) => (false, Some(err)),
                    };
                    emit_event(
                        &self.stdout_lock,
                        &HelperEvent::HotkeyStatus {
                            hotkey: spec,
                            registered,
                            error,
                        },
                    );
                }
            }
            HostCommand::CheckPermissions => {
                emit_event(
                    &self.stdout_lock,
                    &HelperEvent::Permissions {
                        accessibility_trusted: is_accessibility_trusted(),
                    },
                );
            }
            HostCommand::OpenPicker => {
                self.open_picker();
            }
            HostCommand::Shutdown => {
                if let Some(mtm) = MainThreadMarker::new() {
                    NSApplication::sharedApplication(mtm).terminate(None);
                }
            }
        }
    }
}

fn with_main_ctx(f: impl FnOnce(&MainContext)) {
    MAIN_CTX.with(|cell| {
        if let Some(ctx) = cell.borrow().as_ref() {
            f(ctx);
        }
    });
}

pub fn run(ui_html: String) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("zotero-helper must run on the macOS main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    xpaste::observe_app();

    let state = Arc::new(Mutex::new(SharedState::new()));
    let stdout_lock = Arc::new(Mutex::new(()));

    let picker = panel::PickerPanel::new(
        mtm,
        &ui_html,
        |msg| {
            with_main_ctx(|ctx| ctx.handle_ui_message(msg));
        },
        || {
            with_main_ctx(|ctx| {
                if !*ctx.suppress_resign.borrow() && ctx.panel.is_visible() {
                    ctx.hide_picker();
                }
            });
        },
    )?;

    let mut global_hotkey = hotkey::GlobalHotkey::new(|| {
        with_main_ctx(|ctx| {
            if ctx.panel.is_visible() {
                ctx.hide_picker();
            } else {
                ctx.open_picker();
            }
        });
    })?;

    let (hotkey_registered, hotkey_error) = match global_hotkey.register(DEFAULT_HOTKEY) {
        Ok(()) => (true, None),
        Err(err) => (false, Some(err)),
    };

    let ctx = Rc::new(MainContext {
        panel: picker,
        hotkey: RefCell::new(global_hotkey),
        state,
        stdout_lock: Arc::clone(&stdout_lock),
        suppress_resign: RefCell::new(false),
    });

    MAIN_CTX.with(|cell| {
        *cell.borrow_mut() = Some(ctx);
    });

    emit_event(
        &stdout_lock,
        &HelperEvent::Ready {
            accessibility_trusted: is_accessibility_trusted(),
            hotkey: DEFAULT_HOTKEY.to_string(),
            hotkey_registered,
            hotkey_error,
        },
    );

    // Background stdin NDJSON reader: exits the helper cleanly when Zotero closes stdin.
    let reader_stdout_lock = Arc::clone(&stdout_lock);
    thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else {
                break;
            };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            match serde_json::from_str::<HostCommand>(trimmed) {
                Ok(cmd) => {
                    DispatchQueue::main().exec_async(move || {
                        with_main_ctx(|ctx| ctx.handle_host_command(cmd));
                    });
                }
                Err(err) => {
                    emit_event(
                        &reader_stdout_lock,
                        &HelperEvent::Error {
                            message: format!("Failed to parse host command: {err}"),
                        },
                    );
                }
            }
        }
        DispatchQueue::main().exec_async(|| {
            if let Some(mtm) = MainThreadMarker::new() {
                NSApplication::sharedApplication(mtm).terminate(None);
            }
        });
    });

    app.run();
    Ok(())
}
