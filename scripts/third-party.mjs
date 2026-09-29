// Regenerates docs/THIRD_PARTY_DEPENDENCIES.md: every Rust crate (all
// platforms) and every production npm package that ends up in Sonora, with
// its version and license. Run: node scripts/third-party.mjs
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const run = (cmd, args) =>
  execFileSync(cmd, args, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 256 * 1024 * 1024,
    shell: process.platform === "win32",
  });

const meta = JSON.parse(run("cargo", ["metadata", "--format-version", "1"]));
const inGraph = new Set(meta.resolve.nodes.map((n) => n.id));
const crates = meta.packages
  .filter((p) => inGraph.has(p.id) && p.source)
  .map((p) => ({
    name: p.name,
    version: p.version,
    license: (p.license ?? "ver repositorio").replaceAll("/", " OR "),
    url: p.repository ?? `https://crates.io/crates/${p.name}`,
  }))
  .sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));

const npm = JSON.parse(run("pnpm", ["licenses", "list", "--json", "--prod"]));
const packages = Object.entries(npm)
  .flatMap(([license, list]) =>
    list.map((p) => ({
      name: p.name,
      version: (p.versions ?? [p.version]).join(", "),
      license,
      url: p.homepage ?? `https://www.npmjs.com/package/${p.name}`,
    })),
  )
  .sort((a, b) => a.name.localeCompare(b.name));

const cell = (s) => String(s).replaceAll("|", "\\|");
const table = (rows) =>
  [
    "| Paquete | Versión | Licencia |",
    "|---|---|---|",
    ...rows.map((r) => `| [${cell(r.name)}](${r.url}) | ${cell(r.version)} | ${cell(r.license)} |`),
  ].join("\n");

const md = `# Dependencias de terceros (generado)

Generado con \`node scripts/third-party.mjs\` a partir de \`cargo metadata\` y
\`pnpm licenses list --prod\`. No editar a mano. El resumen, las fuentes
tipográficas, las herramientas descargadas bajo demanda (yt-dlp, ffmpeg) y los
servicios web están en [THIRD_PARTY.md](../THIRD_PARTY.md).

Notas de licencia:
- **MPL-2.0** (Symphonia, cssparser, selectors, option-ext, dtoa-short): se usan
  sin modificar; su código fuente está en los repositorios enlazados.
- **Unicode-3.0** (datos ICU): licencia permisiva de los datos de Unicode.
- Donde hay varias opciones (\`MIT OR Apache-2.0\`...), Sonora elige MIT o
  Apache-2.0.

## Rust (${crates.length} crates)

${table(crates)}

## Interfaz, npm (${packages.length} paquetes de producción)

${table(packages)}
`;

writeFileSync(join(root, "docs", "THIRD_PARTY_DEPENDENCIES.md"), md);
console.log(`${crates.length} crates, ${packages.length} npm packages`);
