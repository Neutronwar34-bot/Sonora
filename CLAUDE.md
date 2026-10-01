# Sonora — instrucciones para Claude Code

Sonora es un reproductor de música de escritorio con todas las funciones de Spotify, que usa YouTube Music como catálogo, no reproduce anuncios, descarga música, exporta playlists, las sincroniza con YouTube Music y Spotify, y trae 10 temas con estéticas radicalmente distintas. Su razón de existir es ser **muchísimo más rápido que Spotify**.

## Cómo trabajar (léelo antes de cada sesión)

1. Lee `docs/PROGRESS.md` para saber en qué tarea vas. Si está vacío, empieza en `docs/tasks/fase-0-fundaciones.md`.
2. Lee `docs/tasks/00-como-trabajar.md` una vez por sesión. Define el ciclo tarea → pruebas → commit → PROGRESS.
3. Antes de implementar un módulo, lee su spec en `docs/specs/`. Antes de implementar un tema, lee su ficha en `docs/themes/`.
4. Trabaja **una tarea a la vez**, en orden. No saltes de fase sin cumplir los criterios de aceptación de la anterior.
5. Al terminar cada tarea: pruebas en verde, `cargo clippy` y el linter de TS sin avisos, commit con Conventional Commits, marca la tarea en `docs/PROGRESS.md` con una nota breve.
6. Si una sesión se corta, la siguiente continúa desde `PROGRESS.md`. Deja siempre el repo compilando.

El usuario quiere que avances de forma autónoma. Solo detente a preguntarle cuando necesites algo que únicamente él puede dar (credenciales de Spotify o Google, una decisión de producto que los docs no resuelven). En ese caso, deja la tarea bloqueada anotada en `PROGRESS.md` y sigue con la siguiente que no dependa de ella.

## Documentos

| Documento | Contenido |
|---|---|
| `docs/00-vision.md` | Qué es el producto y la lista completa de funciones |
| `docs/01-arquitectura.md` | Módulos, flujo de datos y decisiones técnicas |
| `docs/02-stack-y-convenciones.md` | Dependencias permitidas, estructura de carpetas, estilo de código |
| `docs/03-rendimiento.md` | Presupuestos de rendimiento obligatorios y cómo medirlos |
| `docs/04-legal-y-riesgos.md` | Límites y riesgos a tener en cuenta |
| `docs/specs/*.md` | Especificación de cada módulo |
| `docs/themes/*.md` | Ficha de diseño de cada uno de los 10 temas |
| `docs/tasks/*.md` | Tareas por fase con criterios de aceptación |
| `docs/PROGRESS.md` | Estado actual (lo actualizas tú) |

## Reglas no negociables

- **Stack fijo:** Tauri 2 + Rust (núcleo) + SolidJS + TypeScript estricto + Vite + pnpm. Nada de Electron, React, Vue ni frameworks con DOM virtual. Nada de librerías de componentes UI (MUI, Chakra, etc.).
- **El trabajo pesado vive en Rust:** red, audio, base de datos, caché, descargas, parsing de YouTube. La interfaz solo pinta y envía intenciones.
- **El callback de audio es tiempo real:** sin asignaciones de memoria, sin locks bloqueantes, sin logging dentro del callback.
- **Nunca bloquees el hilo principal** de Tauri ni el de la interfaz. Todo lo que tarde más de 2 ms va en una tarea async o en un hilo.
- **Presupuestos de rendimiento** (`docs/03-rendimiento.md`): si un cambio los rompe, el cambio no se acepta. Mídelos, no los supongas.
- **Listas grandes siempre virtualizadas** y paginadas por IPC. Nunca mandes más de 500 filas en un mensaje IPC.
- **Temas completos:** cada tema soporta el 100% de las funciones. Un tema cambia la presentación, nunca la lógica. La lógica vive en stores y hooks headless compartidos.
- **Datos persistentes en SQLite** (vía Rust). `localStorage` solo para preferencias efímeras de la UI.
- **Secretos** (tokens OAuth, cookies) en el llavero del sistema con el crate `keyring`. Nunca en texto plano ni en SQLite.
- **Todo lo que depende de YouTube es frágil:** parsers defensivos (devuelven `Option`/`Result`, nunca `unwrap` sobre JSON externo), probados con fixtures grabados, y configuraciones de clientes Innertube en archivos JSON actualizables sin recompilar.

## Cuando YouTube cambie algo

La API interna de YouTube cambia sin aviso. Si algo de búsqueda, navegación o resolución de streams deja de funcionar, consulta el código actual de estas referencias antes de adivinar:
- `yt-dlp` (github.com/yt-dlp/yt-dlp): `yt_dlp/extractor/youtube/` para clientes Innertube, formatos y tokens.
- `ytmusicapi` (github.com/sigma67/ytmusicapi): parsers y parámetros de YouTube Music (licencia MIT; da crédito en `THIRD_PARTY.md` si portas código).

## Entorno local (Windows del usuario)

Todo el toolchain vive en `D:\Repositorios\Reproductor musica\.toolchain` (fuera del repo, nada en C:): Rust (rustup), MSVC + Windows SDK portables, cmake + Ninja portables (compilan libopus; `CMAKE_GENERATOR=Ninja` porque el MSVC portable no es una instalación de Visual Studio), pnpm y sus cachés. Los datos de la app en desarrollo (BD, logs, cachés, perfil de WebView2) van a `.toolchain\appdata` mediante `SONORA_DATA_DIR` y `WEBVIEW2_USER_DATA_FOLDER`. Antes de compilar o ejecutar, carga el entorno:

```
. "/d/Repositorios/Reproductor musica/.toolchain/env.sh"          # Git Bash
. "D:\Repositorios\Reproductor musica\.toolchain\env.ps1"         # PowerShell
```

La máquina es lenta (i5-4300M, 4 hilos): una compilación de Tauri desde cero tarda 20–35 min y el build release con LTO bastante más. Lanza compilaciones largas en segundo plano. `.toolchain\win.ps1` captura la ventana de la app y envía clics/teclas para verificar la interfaz.

## Comandos habituales

```
pnpm install                     # dependencias del frontend
pnpm tauri dev                   # desarrollo (regenera src/ipc/bindings.ts si cambió)
pnpm tauri build                 # binario e instaladores de producción
pnpm lint                        # Biome + tsc
pnpm test                        # tests del frontend (vitest)
cargo test --workspace           # tests de Rust
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
SONORA_UPDATE_BINDINGS=1 cargo test -p sonora bindings   # regenerar bindings IPC
pnpm perf                        # build release + probe + bundle; falla si se supera un techo
pnpm perf --skip-build           # reutiliza el build release existente
```

Ejecutable con `--perf-probe [--perf-report <ruta>]`: arranca, mide arranque, RAM (suma con WebView) y CPU en reposo, escribe el JSON y sale.

## Idioma

Documentación, mensajes de commit y textos de la interfaz: español por defecto (la app tiene i18n español/inglés). Código, identificadores y comentarios en el código: inglés.
