# Fase 0 — Fundaciones

Objetivo: un esqueleto de proyecto que compila en los tres sistemas operativos, con la arquitectura de crates, el contrato IPC tipado, el motor de temas mínimo y la medición de rendimiento funcionando desde el primer día.

## T0.1 — Crear el proyecto Tauri 2 + SolidJS
- Generar con la herramienta oficial (`pnpm create tauri-app`, plantilla SolidJS + TypeScript) en la raíz de este repo, sin borrar `docs/`, `CLAUDE.md`, `README.md` ni `PROMPT_INICIAL.md`.
- Nombre de producto "Sonora", identificador `app.sonora.player` (o similar).
- TypeScript `strict`, Biome configurado, `rustfmt` y `clippy` configurados.
- Ventana principal creada oculta; se muestra al recibir `app_ready` desde la interfaz.
- **Aceptación:** `pnpm tauri dev` abre una ventana con "Sonora"; lint y clippy limpios.

## T0.2 — Workspace de crates
- Convertir la raíz en workspace Cargo con `crates/{common,audio,ytm,resolver,library,cache,downloads,sync,integrations}` y `src-tauri`.
- Cada crate con `lib.rs`, tipo `Error` con `thiserror` y un test trivial.
- `common`: modelos de dominio de `specs/yt-client.md`, cliente HTTP compartido, rutas de la app (`app_data`, `cache_dir`) y configuración de `tracing` con logs rotados.
- **Aceptación:** `cargo test --workspace` pasa; `src-tauri` depende de todos los crates.

## T0.3 — Contrato IPC tipado
- Integrar `tauri-specta` (o `ts-rs` si no es compatible) para generar `src/ipc/bindings.ts`.
- Implementar `app_ready`, `settings_get`, `settings_set` y un evento de ejemplo.
- Tipo `AppError` serializable.
- **Aceptación:** cambiar un tipo en Rust rompe la compilación de TS si no se actualiza su uso.

## T0.4 — Base de datos y ajustes
- `crates/library`: conexión con los PRAGMAs de la spec, hilo de escritura, pool de lectura, `rusqlite_migration` con la migración 001 completa de `specs/library.md`.
- Verificar que FTS5 está disponible (test).
- `Settings` con valores por defecto y persistencia en la tabla `settings`.
- **Aceptación:** tests de migración y de FTS5 pasan; los ajustes sobreviven al reinicio.

## T0.5 — Motor de temas mínimo
- `src/themes/`: tipos `ThemeManifest`, contratos de slots (`contracts.ts`), `registry.ts` con carga dinámica, script en línea en `index.html` que aplica `data-theme` antes del primer paint.
- Shell `classic` básico con las regiones de `specs/ui-shell-and-views.md` vacías.
- Tema `neo` solo con tokens (sin detalles) y `_template`.
- Test de validación de temas (tokens obligatorios, contratos, tamaño del bundle).
- **Aceptación:** la app arranca con Neo; cambiar `data-theme` a mano no rompe nada; test de temas pasa.

## T0.6 — i18n y rutas
- `src/i18n/es.ts` y `en.ts`, función `t()` tipada por claves, detección de idioma del sistema.
- `@solidjs/router` con todas las rutas de la spec como vistas vacías con su título.
- **Aceptación:** navegar entre todas las rutas sin errores; cambiar idioma en ajustes funciona.

## T0.7 — Medición de rendimiento
- Marcas: inicio del proceso, ventana creada, `app_ready`.
- Modo `--perf-probe`: arranca, espera 30 s, mide RAM (suma de procesos, incluido el WebView) y CPU con `sysinfo`, escribe `perf-report.json` y sale.
- Script `pnpm perf`: build release + ejecución del probe + comparación con los techos de `docs/03-rendimiento.md` (falla si se superan).
- Análisis de tamaño del bundle en el build.
- Crear `docs/perf-history.md` con la primera medición.
- **Aceptación:** `pnpm perf` funciona localmente y reporta arranque, RAM, CPU y tamaños.

## T0.8 — CI
- GitHub Actions: lint, tests Rust y TS, build en Windows, macOS y Linux. Perf probe en Linux con `xvfb`.
- **Aceptación:** workflow válido (aunque el usuario aún no haya subido el repo, el archivo debe estar listo).

## T0.9 — Cierre de fase
- Revisar que todo compila en release, actualizar la sección de comandos de `CLAUDE.md`, crear `THIRD_PARTY.md` inicial.
- Registrar medición en `docs/perf-history.md`.
