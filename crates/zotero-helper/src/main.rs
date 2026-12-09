mod citation;
#[cfg(target_os = "macos")]
mod macos;
mod protocol;
mod search;
mod store;

use std::env;
use std::fs;
use std::path::PathBuf;

const FALLBACK_HTML: &str = r#"<!doctype html>
<html><body style="font-family:-apple-system,sans-serif;padding:24px;background:#1e1e1e;color:#fff;border-radius:12px;">
<h3>BibCiTeX Zotero Helper</h3>
<p>Picker UI HTML was not provided (--ui).</p>
</body></html>"#;

fn load_ui_html() -> String {
    let mut args = env::args().skip(1);
    let mut ui_path: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        if arg == "--ui" {
            ui_path = args.next().map(PathBuf::from);
        }
    }
    if let Some(path) = ui_path
        && let Ok(html) = fs::read_to_string(&path)
    {
        return html;
    }
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
        && let Ok(html) = fs::read_to_string(dir.join("picker.html"))
    {
        return html;
    }
    FALLBACK_HTML.to_string()
}

#[cfg(target_os = "macos")]
fn main() {
    let html = load_ui_html();
    if let Err(err) = macos::run(html) {
        eprintln!("zotero-helper error: {err}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("zotero-helper currently supports macOS only.");
    std::process::exit(1);
}
