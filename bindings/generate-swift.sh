#!/bin/bash
# Generate Swift bindings for Xcode or a standalone Cargo build.
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
library="${1:-}"
if [[ -n "$library" && "$library" != /* ]]; then library="$PWD/$library"; fi
cd "$repo"
if [[ -z "$library" ]]; then
    target="$(cargo metadata --locked --no-deps --format-version 1 | /usr/bin/plutil -extract target_directory raw -o - -)"
    library="$target/release/libbibcitex_ffi.dylib"
fi
output="${2:-$repo/bindings/generated/swift}"
if [[ ! -f "$library" ]]; then
    echo "Missing Rust library: $library. Build bibcitex-ffi first." >&2
    exit 1
fi
cargo run --locked --release -p bibcitex-bindgen -- generate \
    "$library" --language swift --no-format \
    --out-dir "$output"
