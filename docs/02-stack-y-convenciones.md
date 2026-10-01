# Stack y convenciones

## Estructura de carpetas objetivo

```
sonora/
├── CLAUDE.md
├── Cargo.toml                 # workspace: crates/* y src-tauri
├── package.json               # frontend (pnpm)
├── vite.config.ts
├── tsconfig.json
├── resources/
│   └── innertube-clients.json # clientes y versiones de Innertube (actualizable)
├── crates/
│   ├── common/
│   ├── audio/
│   ├── ytm/
│   ├── resolver/
│   ├── library/
│   ├── cache/
│   ├── downloads/
│   ├── sync/
│   └── integrations/
├── src-tauri/
│   ├── src/
│   │   ├── main.rs
│   │   ├── state.rs
│   │   ├── commands/          # un archivo por dominio
│   │   ├── events.rs
│   │   └── protocols.rs       # sonora://img, sonora://art
│   ├── capabilities/
│   └── tauri.conf.json
├── src/                       # frontend
│   ├── index.tsx
│   ├── ipc/                   # bindings generados + wrappers
│   ├── stores/                # player, queue, library, search, settings, downloads
│   ├── hooks/                 # lógica headless reutilizable
│   ├── shells/                # classic, console, editorial, windows
│   ├── views/                 # home, search, artist, album, playlist, library...
│   ├── components/base/       # componentes base sin estética fuerte
│   ├── themes/
│   │   ├── registry.ts
│   │   ├── neo/ brutal/ punk/ ma/ terminal/ hifi/ swiss/ win95/ vapor/ aurora/
│   ├── i18n/                  # es.ts, en.ts
│   └── styles/                # reset y utilidades mínimas
├── tests/
│   └── fixtures/              # respuestas grabadas de YouTube Music, Spotify, etc.
├── scripts/                   # perf, actualización de fixtures, utilidades
├── docs/
└── THIRD_PARTY.md
```

## Dependencias Rust recomendadas

| Área | Crate | Nota |
|---|---|---|
| Async | `tokio` | runtime multihilo |
| HTTP | `reqwest` (rustls, gzip, brotli, stream) | un único `Client` compartido con keep-alive |
| Serialización | `serde`, `serde_json` | |
| Errores | `thiserror` (crates), `anyhow` solo en binarios/scripts | |
| Logging | `tracing`, `tracing-subscriber`, `tracing-appender` | logs rotados en el directorio de la app |
| SQLite | `rusqlite` (feature `bundled`) + `rusqlite_migration` | verifica que FTS5 está activo; si no, activa el flag de compilación |
| Audio decode | `symphonia` (features `aac`, `isomp4`, `mkv`, `mp3`, `flac`, `ogg`, `vorbis`, `wav`) | |
| Opus (F2, T5.2) | `symphonia-adapter-libopus` (libopus vía `opusic-sys`) | libopus compilada estática con cmake (Ninja + cl en el PC, toolchain del NDK en Android) |
| Salida de audio | `cpal` | |
| Resampling | `rubato` | |
| Buffer tiempo real | `ringbuf` o `rtrb` | sin locks |
| Canales | `crossbeam-channel` | control del motor |
| Loudness | `ebur128` | normalización de archivos locales/descargados |
| Etiquetas | `lofty` | M4A, Opus, MP3, FLAC |
| Imágenes | `image` + `fast_image_resize` | miniaturas, desenfoque para Aurora, ASCII para Terminal |
| Secretos | `keyring` | |
| Controles del SO | `souvlaki` | SMTC, MPRIS, MediaRemote |
| Discord | `discord-rich-presence` | F3 |
| Huella de audio | `rusty-chromaprint` | F3 |
| Similitud de texto | `strsim` | emparejado en sync |
| Tipos IPC | `specta`, `tauri-specta` | si da problemas con la versión de Tauri, usar `ts-rs` |
| Plugins Tauri | `global-shortcut`, `single-instance`, `window-state`, `opener`, `updater` (F3) | |

## Dependencias frontend permitidas

| Uso | Paquete |
|---|---|
| Framework | `solid-js` |
| Rutas | `@solidjs/router` |
| Listas virtuales | `@tanstack/solid-virtual` |
| Arrastrar y soltar | `@thisbeyond/solid-dnd` (o implementación propia con pointer events) |
| Fuentes | paquetes `@fontsource/*` (licencia OFL), cargados solo por el tema que las usa |
| Iconos | set propio en SVG por tema, o `lucide` importando iconos individuales (nunca el set completo) |
| Tests | `vitest`, `@solidjs/testing-library` |
| Lint/format | `biome` |

Cualquier dependencia nueva de frontend debe justificarse por escrito en el commit y no puede superar 15 KB gzip sin aprobación explícita en `docs/03-rendimiento.md`.

**Prohibido:** lodash completo, moment, date-fns completo, jQuery, librerías de UI, CSS-in-JS en tiempo de ejecución, Tailwind con runtime, frameworks de animación pesados (usar CSS y Web Animations API).

## Convenciones de código

### Rust
- `cargo fmt` y `cargo clippy -- -D warnings` siempre limpios.
- Cada crate expone una API pequeña en `lib.rs` y un tipo `Error` propio con `thiserror`.
- Nada de `unwrap()`/`expect()` fuera de tests y de invariantes documentadas.
- JSON externo se navega con helpers que devuelven `Option` (ver `specs/yt-client.md`).
- Tests unitarios junto al código; tests de integración en `crates/*/tests/` usando fixtures.

### TypeScript / SolidJS
- `strict: true`, sin `any` (usar `unknown` y estrechar).
- Componentes pequeños. La lógica de dominio va en `stores/` y `hooks/`, nunca dentro de componentes de tema.
- Los componentes de tema reciben datos y callbacks; no llaman IPC directamente.
- CSS: archivos `.css` planos por tema con variables CSS; selectores por `data-ui="..."` y clases de tema. Nada de estilos inline salvo valores dinámicos (posición, progreso).
- Animaciones solo con `transform` y `opacity`. Respetar `prefers-reduced-motion`.

### Git
- Conventional Commits: `feat(audio): gapless playback`, `fix(ytm): parse new shelf layout`, `perf(ui): virtualize album list`.
- Un commit por tarea como mínimo; commits intermedios permitidos.

### i18n
- Todos los textos visibles pasan por `t("clave")`. Archivos `src/i18n/es.ts` (por defecto) y `en.ts`.
- Idioma por defecto según el sistema; región para YouTube Music (`gl`) según el sistema, editable en ajustes.
