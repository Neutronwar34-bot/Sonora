#!/usr/bin/env node
// Performance budget check (docs/03-rendimiento.md).
//   pnpm perf                 release build + probe + bundle analysis
//   pnpm perf --skip-build    reuse the existing release build
//   pnpm perf --no-probe      bundle analysis only
//   pnpm perf --runs=5        number of probe runs (median is reported, default 3)
//   pnpm perf --tracks=10000  size of the seeded test library (0 = don't seed)
//   pnpm perf --themes=neo,brutal  themes to measure (one probe series each)
// Exits with code 1 when a ceiling is exceeded.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const args = new Set(process.argv.slice(2));
const isWin = process.platform === "win32";
const KB = 1024;
const MB = 1024 * 1024;

// Objective / ceiling pairs. Ceilings fail the run.
const BUDGETS = {
  startup_ms: { target: 500, ceiling: 800, unit: "ms" },
  ram_mb: { target: 120, ceiling: isWin ? 200 : 150, unit: "MB" },
  cpu_idle_percent: { target: 1, ceiling: 3, unit: "%" },
  initial_js_gzip: { target: 80 * KB, ceiling: 120 * KB, unit: "B" },
  theme_gzip: { target: 30 * KB, ceiling: 60 * KB, unit: "B" },
  theme_fonts: { target: 80 * KB, ceiling: 150 * KB, unit: "B" },
  installer: { target: 15 * MB, ceiling: 25 * MB, unit: "B" },
};

function run(cmd, cmdArgs, opts = {}) {
  const res = spawnSync(cmd, cmdArgs, { cwd: root, stdio: "inherit", shell: isWin, ...opts });
  if (res.status !== 0) {
    console.error(`\n✗ ${cmd} ${cmdArgs.join(" ")} failed (${res.status})`);
    process.exit(res.status ?? 1);
  }
}

const gz = (buf) => gzipSync(buf, { level: 9 }).length;
const exePath = join(root, "target", "release", isWin ? "sonora.exe" : "sonora");

// ---------------------------------------------------------------- build
if (!args.has("--skip-build")) {
  run("pnpm", ["tauri", "build", "--no-bundle"]);
}

// ---------------------------------------------------------------- bundle analysis
function analyzeBundle() {
  const dist = join(root, "dist");
  const manifestPath = join(dist, ".vite", "manifest.json");
  if (!existsSync(manifestPath)) throw new Error("dist/.vite/manifest.json missing; run the build");
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  const size = (file) => gz(readFileSync(join(dist, file)));

  // Initial JS: the entry chunk plus its static imports, recursively.
  const initial = new Set();
  const initialCss = new Set();
  const walk = (key) => {
    const chunk = manifest[key];
    if (!chunk || initial.has(chunk.file)) return;
    initial.add(chunk.file);
    for (const css of chunk.css ?? []) initialCss.add(css);
    for (const imp of chunk.imports ?? []) walk(imp);
  };
  const entry = Object.keys(manifest).find((k) => manifest[k].isEntry);
  if (!entry) throw new Error("no entry chunk in manifest");
  walk(entry);
  const initialJs = [...initial].reduce((n, f) => n + size(f), 0);
  const initialCssGz = [...initialCss].reduce((n, f) => n + size(f), 0);

  // Per theme: every chunk whose source lives in src/themes/<id>/ (manifest,
  // inline CSS, components, fonts) plus static imports not already initial.
  const themesDir = join(root, "src", "themes");
  const themes = readdirSync(themesDir, { withFileTypes: true })
    .filter((d) => d.isDirectory() && !d.name.startsWith("_"))
    .map((d) => d.name);
  const themeReport = {};
  for (const id of themes) {
    const files = new Set();
    const fonts = new Set();
    const add = (key) => {
      const chunk = manifest[key];
      if (!chunk || initial.has(chunk.file) || files.has(chunk.file)) return;
      // Font files appear as manifest entries too: they have their own budget.
      if (/\.(woff2?|ttf|otf)$/.test(chunk.file)) {
        fonts.add(chunk.file);
        return;
      }
      files.add(chunk.file);
      for (const css of chunk.css ?? []) files.add(css);
      for (const asset of chunk.assets ?? []) {
        if (/\.(woff2?|ttf|otf)$/.test(asset)) fonts.add(asset);
      }
      for (const imp of chunk.imports ?? []) add(imp);
    };
    for (const key of Object.keys(manifest)) {
      const src = manifest[key].src ?? key;
      if (src.startsWith(`src/themes/${id}/`)) add(key);
    }
    themeReport[id] = {
      js_css_gzip: [...files].reduce((n, f) => n + size(f), 0),
      fonts_bytes: [...fonts].reduce((n, f) => n + statSync(join(dist, f)).size, 0),
      files: [...files],
    };
  }

  const bundleDir = join(root, "target", "release", "bundle");
  const installers = [];
  const findInstallers = (dir) => {
    if (!existsSync(dir)) return;
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      const p = join(dir, e.name);
      if (e.isDirectory()) findInstallers(p);
      else if (/\.(msi|exe|dmg|deb|AppImage|rpm)$/.test(e.name)) {
        installers.push({ file: relative(root, p), bytes: statSync(p).size });
      }
    }
  };
  findInstallers(bundleDir);

  return {
    initial_js_gzip: initialJs,
    initial_css_gzip: initialCssGz,
    initial_files: [...initial, ...initialCss],
    themes: themeReport,
    binary_bytes: existsSync(exePath) ? statSync(exePath).size : null,
    installers,
  };
}

// ---------------------------------------------------------------- probe
const argValue = (name, fallback) =>
  [...args].find((a) => a.startsWith(`--${name}=`))?.split("=")[1] ?? fallback;
const dataDir = join(root, "target", "perf-data");
const dbPath = join(dataDir, "data", "app.sonora.player", "sonora.db");

/** Seeds the test library and selects `theme` (crates/library/examples/seed.rs). */
function seed(tracks, theme) {
  console.log(`· seeding ${tracks} tracks, theme ${theme}…`);
  run("cargo", [
    "run",
    "--release",
    "-q",
    "-p",
    "sonora-library",
    "--example",
    "seed",
    "--",
    dbPath,
    String(tracks),
    theme,
  ]);
}

function runProbe(theme) {
  if (!existsSync(exePath)) throw new Error(`release binary not found: ${exePath}`);
  const env = {
    ...process.env,
    SONORA_DATA_DIR: dataDir,
    WEBVIEW2_USER_DATA_FOLDER: join(dataDir, "webview2"),
  };
  const report = join(root, "perf-report.json");
  const launch = () => {
    const res = spawnSync(exePath, ["--perf-probe", "--perf-report", report], {
      cwd: root,
      env,
      stdio: "inherit",
      timeout: 120_000,
    });
    if (res.status !== 0) throw new Error(`probe exited with ${res.status ?? res.signal}`);
    return JSON.parse(readFileSync(report, "utf8"));
  };
  const tracks = Number(argValue("tracks", "10000"));
  if (tracks > 0) seed(tracks, theme);
  if (!existsSync(join(dataDir, "webview2"))) {
    // First launch creates the WebView profile; measure the next ones.
    mkdirSync(dataDir, { recursive: true });
    console.log("· warm-up launch (creates the WebView profile)…");
    launch();
  }
  const runs = Math.max(1, Number(argValue("runs", "3")));
  const reports = [];
  for (let i = 1; i <= runs; i++) {
    console.log(`· [${theme}] measuring run ${i}/${runs} (≈30 s)…`);
    reports.push(launch());
  }
  // Median by startup time keeps the metrics of one coherent run.
  reports.sort((a, b) => (a.startup_ms ?? 0) - (b.startup_ms ?? 0));
  const median = reports[Math.floor(reports.length / 2)];
  median.startup_runs_ms = reports.map((r) => r.startup_ms);
  median.theme = theme;
  writeFileSync(
    report,
    `${JSON.stringify(median, null, 2)}
`,
  );
  return median;
}

// ---------------------------------------------------------------- report
const results = [];
function check(value, budget, label) {
  results.push({
    label,
    value: value ?? "n/a",
    target: budget.target,
    ceiling: budget.ceiling,
    unit: budget.unit,
    ok: value == null || value <= budget.ceiling,
    onTarget: value == null || value <= budget.target,
  });
}

const fmt = (v, unit) => {
  if (typeof v !== "number") return String(v);
  if (unit === "B") return v >= MB ? `${(v / MB).toFixed(2)} MB` : `${(v / KB).toFixed(1)} KB`;
  return `${Number.isInteger(v) ? v : v.toFixed(2)} ${unit}`;
};

const bundle = analyzeBundle();
check(bundle.initial_js_gzip, BUDGETS.initial_js_gzip, "JS inicial (gzip)");
for (const [id, t] of Object.entries(bundle.themes)) {
  check(t.js_css_gzip, BUDGETS.theme_gzip, `Tema ${id}: JS+CSS (gzip)`);
  check(t.fonts_bytes, BUDGETS.theme_fonts, `Tema ${id}: fuentes`);
}
const installer = bundle.installers.reduce((m, i) => Math.max(m, i.bytes), 0) || null;
check(installer, BUDGETS.installer, "Instalador");

const probes = [];
if (!args.has("--no-probe")) {
  for (const theme of argValue("themes", "neo,brutal").split(",")) {
    const probe = runProbe(theme);
    probes.push(probe);
    check(probe.startup_ms, BUDGETS.startup_ms, `[${theme}] Arranque hasta app_ready`);
    check(probe.ram_mb, BUDGETS.ram_mb, `[${theme}] RAM privada en reposo (30 s)`);
    check(probe.cpu_idle_percent, BUDGETS.cpu_idle_percent, `[${theme}] CPU en reposo`);
  }
  writeFileSync(
    join(root, "perf-report.json"),
    `${JSON.stringify(probes, null, 2)}
`,
  );
}

writeFileSync(join(root, "bundle-report.json"), `${JSON.stringify(bundle, null, 2)}\n`);

console.log("\nPresupuestos de rendimiento");
console.log("─".repeat(78));
for (const r of results) {
  const mark = !r.ok ? "✗" : r.onTarget ? "✓" : "~";
  console.log(
    `${mark} ${r.label.padEnd(34)} ${fmt(r.value, r.unit).padStart(12)}   objetivo ${fmt(r.target, r.unit)} · techo ${fmt(r.ceiling, r.unit)}`,
  );
}
if (bundle.binary_bytes) console.log(`· Binario: ${fmt(bundle.binary_bytes, "B")}`);
for (const probe of probes) {
  const ui = probe.startup_ms - probe.window_created_ms;
  console.log(
    `· [${probe.theme}] Arranque: ventana+WebView ${probe.window_created_ms} ms + interfaz ${ui} ms · runs ${probe.startup_runs_ms.join(", ")} ms · CPUs ${probe.cpus}`,
  );
  console.log(
    `· [${probe.theme}] RAM: privada ${probe.ram_mb.toFixed(1)} MB · suma de working sets ${probe.ram_rss_sum_mb.toFixed(1)} MB`,
  );
  for (const p of probe.processes) {
    console.log(
      `  - ${p.name} (${p.pid}): ${p.mb.toFixed(1)} MB privados / ${p.rss_mb.toFixed(1)} MB WS`,
    );
  }
}
console.log("─".repeat(78));

const failed = results.filter((r) => !r.ok);
if (failed.length) {
  console.error(`✗ ${failed.length} techo(s) superado(s)`);
  process.exit(1);
}
console.log("✓ Dentro de los techos");
