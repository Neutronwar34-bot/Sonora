# Software de terceros

Sonora se construye sobre los siguientes proyectos. Esta página resume las dependencias directas, las fuentes tipográficas, las herramientas que se descargan bajo demanda y los servicios web. La relación **completa** (todas las dependencias transitivas de Rust y npm, con versión y licencia) está en [docs/THIRD_PARTY_DEPENDENCIES.md](docs/THIRD_PARTY_DEPENDENCIES.md). Se regenera con `node scripts/third-party.mjs`.

Ninguna dependencia es GPL. Las MPL-2.0 (Symphonia y otras) se usan sin modificar. ffmpeg (LGPL) no se distribuye: se descarga solo si el usuario lo pide.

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
| [symphonia](https://github.com/pdeljanov/Symphonia) | Demux y decodificación de audio (AAC/M4A, MP3, FLAC, OGG, WAV) | MPL-2.0 (se usa sin modificar; el código fuente está disponible en su repositorio) |
| [cpal](https://github.com/RustAudio/cpal) | Salida de audio | Apache-2.0 |
| [rubato](https://github.com/HEnquist/rubato), `audioadapter-buffers` | Conversión de frecuencia de muestreo | MIT |
| [rtrb](https://github.com/mgeier/rtrb) | Ring buffer sin locks entre motor y callback | MIT o Apache-2.0 |
| [crossbeam-channel](https://github.com/crossbeam-rs/crossbeam) | Canales del motor de audio | MIT o Apache-2.0 |
| [sha2](https://github.com/RustCrypto/hashes) | Verificación de yt-dlp | MIT o Apache-2.0 |
| [sys-locale](https://github.com/1Password/sys-locale) | Idioma y región del sistema para YouTube Music | MIT o Apache-2.0 |
| [image](https://github.com/image-rs/image) | Carátulas incrustadas | MIT o Apache-2.0 |
| [ogg](https://github.com/RustAudio/ogg) | Contenedor Ogg al convertir descargas a Opus sin recodificar | BSD-3-Clause |
| [strsim](https://github.com/rapidfuzz/strsim-rs) | Similitud de textos del emparejador | MIT |
| [unicode-normalization](https://github.com/unicode-rs/unicode-normalization) | Normalización de títulos | MIT o Apache-2.0 |
| [notify](https://github.com/notify-rs/notify) | Vigilar carpetas de música locales | CC0-1.0 o Artistic-2.0 |
| [keyring](https://github.com/hwchen/keyring-rs) | Secretos en el llavero del sistema | MIT o Apache-2.0 |
| [md-5, sha1](https://github.com/RustCrypto/hashes) | Firma de Last.fm y SAPISIDHASH de YouTube Music | MIT o Apache-2.0 |
| [csv](https://github.com/BurntSushi/rust-csv) | Exportar e importar playlists en CSV | MIT o Unlicense |
| [quick-xml](https://github.com/tafia/quick-xml) | Exportar e importar playlists en XSPF | MIT |
| [zip](https://github.com/zip-rs/zip2) | Exportación masiva y extracción de ffmpeg | MIT |
| [tauri-plugin-dialog](https://github.com/tauri-apps/plugins-workspace) | Diálogos de abrir y guardar | MIT o Apache-2.0 |

## Interfaz (TypeScript)

| Proyecto | Uso | Licencia |
|---|---|---|
| [SolidJS](https://www.solidjs.com) | Framework de interfaz | MIT |
| [@solidjs/router](https://github.com/solidjs/solid-router) | Rutas | MIT |
| [@tauri-apps/api](https://github.com/tauri-apps/tauri), `@tauri-apps/plugin-opener` | Puente con Tauri | MIT o Apache-2.0 |

## Herramientas que se descargan bajo demanda (no se distribuyen con la app)

- **yt-dlp** — https://github.com/yt-dlp/yt-dlp/releases (Unlicense). Ruta de respaldo del resolutor; se verifica con `SHA2-256SUMS`.
- **ffmpeg** — build «lgpl-shared» de BtbN: https://github.com/BtbN/FFmpeg-Builds/releases/tag/latest (`ffmpeg-master-latest-win64-lgpl-shared.zip`, LGPL-2.1 o posterior; incluye libmp3lame, LGPL). Solo si el usuario elige descargar en MP3 y lo confirma; se verifica con `checksums.sha256` y se guardan únicamente `ffmpeg.exe` y sus bibliotecas en `<datos>/bin/ffmpeg/`. En macOS y Linux se usa el ffmpeg del sistema.

## Herramientas de desarrollo (no se distribuyen)

Vite, vite-plugin-solid, TypeScript, Biome, Vitest, jsdom, @solidjs/testing-library, @tauri-apps/cli: MIT o Apache-2.0.

## Créditos de referencia

- [yt-dlp](https://github.com/yt-dlp/yt-dlp) (Unlicense) y [ytmusicapi](https://github.com/sigma67/ytmusicapi) (MIT) se consultan como referencia de la API de YouTube Music.
- `crates/ytm/src/search.rs`: los valores `params` de los filtros de búsqueda proceden de ytmusicapi (`parsers/search.py`, `get_search_params`).

  > ytmusicapi — MIT License — Copyright (c) 2026 sigma67
  >
  > Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions: The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED.

## Añadidos en T1.7–T1.12

| Proyecto | Uso | Licencia |
|---|---|---|
| [lofty](https://github.com/Serial-ATA/lofty-rs) | Etiquetas y carátula de los archivos descargados | MIT o Apache-2.0 |
| [souvlaki](https://github.com/Sinono3/souvlaki) | Controles multimedia del sistema (SMTC, MPRIS, Now Playing) | MIT |
| `tauri-plugin-global-shortcut`, `tauri-plugin-dialog` | Atajos globales y selector de carpeta | MIT o Apache-2.0 |
| [criterion](https://github.com/bheisler/criterion.rs) (solo benchmarks) | Benchmarks de la biblioteca | MIT o Apache-2.0 |
| [Bricolage Grotesque](https://github.com/ateliertriay/bricolage) (vía [Fontsource](https://fontsource.org)) | Tipografía de títulos del tema Neo (archivos en `src/themes/neo/fonts`) | SIL OFL 1.1 |
| [Onest](https://github.com/simpals/onest) (vía Fontsource) | Tipografía de texto del tema Neo | SIL OFL 1.1 |
| [Archivo](https://github.com/Omnibus-Type/Archivo) (vía Fontsource, variable con eje `wdth`) | Títulos del tema Brutal (`src/themes/brutal/fonts`) | SIL OFL 1.1 |
| [IBM Plex Mono](https://github.com/IBM/plex) (vía Fontsource) | Texto y datos del tema Brutal | SIL OFL 1.1 |
| [Anton](https://github.com/googlefonts/AntonFont) (vía Fontsource) | Títulos del tema Punk Zine (`src/themes/punk/fonts`) | SIL OFL 1.1 |
| [Special Elite](https://fonts.google.com/specimen/Special+Elite) (vía Fontsource) | Texto del tema Punk Zine | SIL OFL 1.1 |
| [Bungee](https://github.com/djrrb/Bungee) (vía Fontsource) | Letras recortadas del tema Punk Zine | SIL OFL 1.1 |
| [Rubik Mono One](https://github.com/googlefonts/rubik) (vía Fontsource) | Datos del tema Punk Zine | SIL OFL 1.1 |
| [Shippori Mincho](https://github.com/fontdasu/ShipporiMincho) (vía Fontsource, subconjunto latino) | Títulos del tema Ma (`src/themes/ma/fonts`) | SIL OFL 1.1 |
| [Zen Kaku Gothic New](https://github.com/googlefonts/zen-kakugothic) (vía Fontsource, subconjunto latino) | Interfaz del tema Ma | SIL OFL 1.1 |
| [VT323](https://github.com/phoikoi/VT323) (vía Fontsource) | Títulos del tema Terminal (`src/themes/terminal/fonts`, junto a IBM Plex Mono) | SIL OFL 1.1 |
| [DSEG7 Classic](https://github.com/keshikan/DSEG) (paquete npm `dseg`) | Display de segmentos del tema Hi-Fi (`src/themes/hifi/fonts`) | SIL OFL 1.1 |
| [Barlow Condensed](https://github.com/jpt/barlow) (vía Fontsource) | Rótulos y listas del tema Hi-Fi | SIL OFL 1.1 |
| [Inter Tight](https://github.com/rsms/inter) (vía Fontsource) | Única familia del tema Suizo (`src/themes/swiss/fonts`) | SIL OFL 1.1 |
| [Pixelify Sans](https://github.com/eifetx/Pixelify-Sans) (vía Fontsource) | Títulos y rótulos del tema Win95 (`src/themes/win95/fonts`); los iconos de píxeles son originales de Sonora | SIL OFL 1.1 |
| [Dela Gothic One](https://github.com/syakuzen/DelaGothic) (vía Fontsource) | Titulares del tema Vaporwave (`src/themes/vapor/fonts`) | SIL OFL 1.1 |
| [Zen Maru Gothic](https://github.com/googlefonts/zen-marugothic) (vía Fontsource) | Texto del tema Vaporwave; el busto, las palmeras y el delfín son SVG originales de Sonora | SIL OFL 1.1 |
| [Plus Jakarta Sans](https://github.com/tokotype/PlusJakartaSans) (vía Fontsource) | Tipografía del tema Aurora (`src/themes/aurora/fonts`) | SIL OFL 1.1 |
| [ebur128](https://github.com/sdroege/ebur128) | Medición de loudness EBU R128 para normalizar | MIT |
| [symphonia-adapter-libopus](https://crates.io/crates/symphonia-adapter-libopus) + [opusic-sys](https://crates.io/crates/opusic-sys) | Decodificación Opus con libopus (compilada dentro de la app con cmake) | MIT o Apache-2.0 |
| [libopus](https://opus-codec.org/) (incluida por opusic-sys) | Decodificador Opus de referencia | BSD-3-Clause |
| [base64](https://github.com/marshallpierce/rust-base64) | Imágenes PNG del Wrapped que envía la interfaz | MIT o Apache-2.0 |
| [discord-rich-presence](https://github.com/vionya/discord-rich-presence) | Rich Presence de Discord por IPC local | MIT |
| [rusty-chromaprint](https://github.com/darksv/rusty-chromaprint) | Huella acústica compatible con Chromaprint/`fpcalc` para AcoustID | MIT |
| [AcoustID](https://acoustid.org) y [MusicBrainz](https://musicbrainz.org) (servicios web) | Reconocimiento por huella y metadatos (ISRC, pista, fecha, sello); datos de MusicBrainz bajo CC0 | Clave de aplicación gratuita del usuario |

## Servicios web que usa Sonora

| Servicio | Uso | Condiciones |
|---|---|---|
| YouTube Music (API interna Innertube) | Catálogo, búsqueda, streams, biblioteca con sesión | Uso personal; API no documentada |
| YouTube Data API v3 | Sincronización opcional con cuota del proyecto del usuario | Términos de Google APIs |
| Spotify (Web API, página de embed y sesión del reproductor web) | Importar, exportar y reflejar la biblioteca del usuario | Uso personal; la sesión web usa APIs no documentadas |
| LRCLIB | Letras sincronizadas | Gratuito, sin clave |
| SponsorBlock | Saltar segmentos sin música | Datos CC BY-NC-SA 4.0 |
| Last.fm, ListenBrainz | Scrobbling | Clave o token del usuario |
| AcoustID, MusicBrainz | Metadatos por huella | Clave gratuita del usuario; datos de MusicBrainz CC0 |
| Discord (IPC local) | Rich Presence | Application ID del usuario |
| Odesli / song.link | Enlaces para compartir en todas las plataformas | Gratuito, sin clave |

