# Software de terceros

Sonora se construye sobre los siguientes proyectos. Esta lista cubre las dependencias directas; la relación completa de dependencias transitivas con sus licencias se generará automáticamente en T3.15.

## Núcleo (Rust)

| Proyecto | Uso | Licencia |
|---|---|---|
| [Tauri](https://tauri.app) (`tauri`, `tauri-build`, `tauri-plugin-opener`) | Ventana, WebView e IPC | MIT o Apache-2.0 |
| [specta](https://github.com/specta-rs/specta), [tauri-specta](https://github.com/specta-rs/tauri-specta), `specta-typescript` | Tipos IPC generados para TypeScript | MIT |
| [SQLite](https://sqlite.org) (vía `rusqlite`, `libsqlite3-sys` bundled) | Base de datos | Dominio público |
| [rusqlite](https://github.com/rusqlite/rusqlite) | Acceso a SQLite | MIT |
| [rusqlite_migration](https://github.com/cljoly/rusqlite_migration) | Migraciones de esquema | Apache-2.0 |
| [tokio](https://tokio.rs) | Runtime asíncrono y canales | MIT |
| [reqwest](https://github.com/seanmonstar/reqwest) (con rustls) | Cliente HTTP | MIT o Apache-2.0 |
| [serde](https://serde.rs), `serde_json` | Serialización | MIT o Apache-2.0 |
| [thiserror](https://github.com/dtolnay/thiserror) | Tipos de error | MIT o Apache-2.0 |
| [tracing](https://github.com/tokio-rs/tracing), `tracing-subscriber`, `tracing-appender` | Logs | MIT |
| [dirs](https://github.com/dirs-dev/dirs-rs) | Directorios del sistema | MIT o Apache-2.0 |
| [sysinfo](https://github.com/GuillaumeGomez/sysinfo) | Medición de RAM y CPU (`--perf-probe`) | MIT |
| [windows-sys](https://github.com/microsoft/windows-rs) | Memoria privada por proceso en Windows (`--perf-probe`) | MIT o Apache-2.0 |

## Interfaz (TypeScript)

| Proyecto | Uso | Licencia |
|---|---|---|
| [SolidJS](https://www.solidjs.com) | Framework de interfaz | MIT |
| [@solidjs/router](https://github.com/solidjs/solid-router) | Rutas | MIT |
| [@tauri-apps/api](https://github.com/tauri-apps/tauri), `@tauri-apps/plugin-opener` | Puente con Tauri | MIT o Apache-2.0 |

## Herramientas de desarrollo (no se distribuyen)

Vite, vite-plugin-solid, TypeScript, Biome, Vitest, jsdom, @solidjs/testing-library, @tauri-apps/cli: MIT o Apache-2.0.

## Créditos de referencia

- [yt-dlp](https://github.com/yt-dlp/yt-dlp) (Unlicense) y [ytmusicapi](https://github.com/sigma67/ytmusicapi) (MIT) se consultan como referencia de la API de YouTube Music. Si se porta código de ytmusicapi, se indicará aquí con su aviso de copyright.
