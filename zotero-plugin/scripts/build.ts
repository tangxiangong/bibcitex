import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const pluginRoot = resolve(__dirname, "..");
const repoRoot = resolve(pluginRoot, "..");
const distDir = join(pluginRoot, "dist");
const buildDir = join(pluginRoot, "build");
const xpiPath = join(buildDir, "bibcitex-zotero.xpi");

function findHelperBinary(): string {
  const explicit = process.env.ZOTERO_HELPER_BIN;
  if (explicit && existsSync(explicit)) {
    return explicit;
  }

  // Locate Cargo target directory (respects custom target symlinks or cargo metadata).
  const metaProc = Bun.spawnSync(["cargo", "metadata", "--no-deps", "--format-version", "1"], {
    cwd: repoRoot,
    stdout: "pipe",
    stderr: "pipe",
  });
  if (metaProc.exitCode === 0) {
    try {
      const meta = JSON.parse(metaProc.stdout.toString());
      if (meta.target_directory) {
        const releaseBin = join(meta.target_directory, "release", "zotero-helper");
        if (existsSync(releaseBin)) return releaseBin;
        const debugBin = join(meta.target_directory, "debug", "zotero-helper");
        if (existsSync(debugBin)) return debugBin;
      }
    } catch {
      // Fall through to default target path.
    }
  }

  const fallbackRelease = join(repoRoot, "target", "release", "zotero-helper");
  if (existsSync(fallbackRelease)) return fallbackRelease;
  const fallbackDebug = join(repoRoot, "target", "debug", "zotero-helper");
  if (existsSync(fallbackDebug)) return fallbackDebug;

  throw new Error(
    "未找到编译好的 zotero-helper 二进制，请先运行 `cargo build --release -p zotero-helper` 或设置 ZOTERO_HELPER_BIN",
  );
}

async function main(): Promise<void> {
  rmSync(distDir, { recursive: true, force: true });
  mkdirSync(join(distDir, "ui"), { recursive: true });
  mkdirSync(join(distDir, "content"), { recursive: true });
  mkdirSync(join(distDir, "bin", "darwin"), { recursive: true });
  mkdirSync(buildDir, { recursive: true });

  // 1. Bundle picker WebView UI into a single self-contained HTML file.
  const uiBundle = await Bun.build({
    entrypoints: [join(pluginRoot, "ui", "picker.ts")],
    target: "browser",
    format: "iife",
    minify: true,
  });
  if (!uiBundle.success) {
    throw new Error(`UI 打包失败: ${uiBundle.logs.map(String).join("\n")}`);
  }
  const uiJs = await uiBundle.outputs[0].text();
  const uiCss = readFileSync(join(pluginRoot, "ui", "styles.css"), "utf8");
  const uiTemplate = readFileSync(join(pluginRoot, "ui", "index.html"), "utf8");
  const pickerHtml = uiTemplate
    .replace("/*__INLINE_CSS__*/", () => uiCss)
    .replace("/*__INLINE_JS__*/", () => uiJs);
  writeFileSync(join(distDir, "ui", "picker.html"), pickerHtml, "utf8");

  // 2. Bundle Zotero 8 bootstrap.js.
  const bootBundle = await Bun.build({
    entrypoints: [join(pluginRoot, "src", "bootstrap.ts")],
    target: "browser",
    format: "iife",
    minify: false,
  });
  if (!bootBundle.success) {
    throw new Error(`bootstrap.js 打包失败: ${bootBundle.logs.map(String).join("\n")}`);
  }
  const bootJs = await bootBundle.outputs[0].text();
  // Zotero 8 looks for top-level `install`, `startup`, `shutdown`, `uninstall`,
  // `onMainWindowLoad`, `onMainWindowUnload` functions in bootstrap.js.
  const bootstrapWrapper = `${bootJs}
function install(data, reason) { return globalThis.install?.(data, reason); }
function startup(data, reason) { return globalThis.startup?.(data, reason); }
function shutdown(data, reason) { return globalThis.shutdown?.(data, reason); }
function uninstall(data, reason) { return globalThis.uninstall?.(data, reason); }
function onMainWindowLoad(data) { return globalThis.onMainWindowLoad?.(data); }
function onMainWindowUnload(data) { return globalThis.onMainWindowUnload?.(data); }
`;
  writeFileSync(join(distDir, "bootstrap.js"), bootstrapWrapper, "utf8");

  // 3. Copy manifest, preference pane, and native macOS helper binary.
  cpSync(join(pluginRoot, "manifest.json"), join(distDir, "manifest.json"));
  cpSync(
    join(pluginRoot, "content", "prefs.xhtml"),
    join(distDir, "content", "prefs.xhtml"),
  );

  const helperBin = findHelperBinary();
  cpSync(helperBin, join(distDir, "bin", "darwin", "zotero-helper"));

  // 4. Zip dist/ into a single installable .xpi.
  rmSync(xpiPath, { force: true });
  const zipProc = Bun.spawnSync(["zip", "-rq", xpiPath, "."], {
    cwd: distDir,
    stdout: "inherit",
    stderr: "inherit",
  });
  if (zipProc.exitCode !== 0) {
    throw new Error(`zip 打包失败 (exit ${zipProc.exitCode})`);
  }

  console.log(`Built ${xpiPath} (helper: ${helperBin})`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
