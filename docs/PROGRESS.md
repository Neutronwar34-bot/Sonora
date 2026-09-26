# Progreso

Leyenda: `[ ]` pendiente · `[~]` en curso · `[x]` hecha · `[!]` bloqueada (indicar motivo)

Formato de nota: `[x] T0.1 — 2026-09-24 — qué se hizo / decisiones / deudas`

## Tarea actual
T2.1 (fase 1 cerrada salvo el bloqueo del arranque en esta máquina)

## Fase 0 — Fundaciones
- [x] T0.1 — 2026-09-23 — Plantilla oficial solid-ts integrada; ventana oculta hasta `app_ready` (con respaldo a 5 s); Biome, rustfmt y clippy configurados; workspace Cargo en la raíz (edition 2024). Toolchain local en `../.toolchain` (MSVC portable, rustup, pnpm) con `env.sh`/`env.ps1`. La primera compilación tarda ~30 min en esta máquina.
- [x] T0.2 — 2026-09-23 — Workspace con 9 crates (`sonora-*`), cada uno con `Error` (thiserror) y test; `common` con modelos de dominio, cliente `reqwest` compartido (rustls, gzip, brotli, timeout 8 s), `AppPaths` (misma ruta que Tauri: base + identificador) y `tracing` con logs diarios rotados (7 archivos). `src-tauri` depende de todos e inicia logging al arrancar.
- [x] T0.3 — 2026-09-24 — tauri-specta rc.25 (versión fijada con `=`) genera `src/ipc/bindings.ts`; comandos `app_ready`, `settings_get`, `settings_set` y evento `settings-changed`; `AppError { code, message }`; wrapper `src/ipc/index.ts` (`call()` lanza `IpcError`). Verificado: renombrar un campo rompe `tsc`. Manifiesto de Windows incrustado por el linker para que los tests de `src-tauri` arranquen (evita STATUS_ENTRYPOINT_NOT_FOUND). Ajustes aún en memoria (persistencia en T0.4).
- [x] T0.4 — 2026-09-24 — `sonora-library`: rusqlite 0.40 (bundled, FTS5 verificado) + rusqlite_migration con la migración 001 completa y triggers FTS; hilo de escritura con cola de closures (`write`/`write_blocking`), pool de 3 lecturas `query_only`. Ajustes persistidos por sección con fusión sobre valores por defecto; test de reinicio. La app abre la BD en un hilo aparte y `settings_get/set` esperan a que esté lista. `rust-version` subido a 1.95. Nota en la spec sobre `VACUUM` y rowid de FTS.
- [x] T0.5 — 2026-09-24 — `src/themes/`: `ThemeManifest`, contratos de los 35 slots, `registry.ts` con `import()` de manifiesto y CSS (`?inline`, un único `<style data-theme-css>` activo; View Transitions si no hay movimiento reducido), script en línea en `index.html` que pone `data-theme` antes del primer paint, shell `classic` con sus regiones, Neo solo con tokens y `_template`. Test de temas: tokens obligatorios, manifiesto, slots conocidos y tamaño CSS gzip. `base.css` tiene valores de reserva, así que un `data-theme` desconocido no rompe la interfaz. Commit conjunto con T0.6 (comparten `App.tsx`).
- [x] T0.6 — 2026-09-24 — `src/i18n` (es por defecto, en bajo demanda) con `t()` tipado por claves, detección del idioma del sistema y sobrescrituras de voz por tema; `@solidjs/router` con las 15 rutas de la spec como vistas vacías lazy; ajustes con selector de idioma. Verificado en la app: navegación y cambio de idioma que sobrevive al reinicio (leído de SQLite). Nuevo `SONORA_DATA_DIR` (en `env.sh`/`env.ps1`) para que los datos de desarrollo vivan en D:.
- [x] T0.7 — 2026-09-24 — Marcas (inicio de `main`, ventana creada, `app_ready`), modo `--perf-probe` (CPU en reposo de 15 a 30 s, RAM a los 30 s sobre el árbol de procesos), `pnpm perf` (build release, calentamiento + mediana de 3 arranques, análisis del bundle con el manifiesto de Vite, compara con techos). Spec corregida: la RAM se mide como memoria privada (WS privado en Windows vía `QueryWorkingSet`, PSS en Linux); la suma de WS contaba las DLL de Chromium 7 veces (304 MB frente a 76 MB reales). Primera medición en `docs/perf-history.md`: todo en verde salvo el arranque (2.8 s, ver Bloqueos).
- [x] T0.8 — 2026-09-24 — `.github/workflows/ci.yml`: job de lint y tests (Biome+tsc, vitest, rustfmt, clippy `-D warnings`, `cargo test`) en Ubuntu; build con `pnpm tauri build` en Windows, macOS y Ubuntu con artefactos; `pnpm perf` en Linux con `xvfb-run`. YAML validado localmente; sin ejecutar hasta que el repo esté en GitHub. (El archivo entró en el commit de T0.5/T0.6.)
- [x] T0.9 — 2026-09-24 — Build release OK (7.1 MB), `CLAUDE.md` con comandos y entorno local, `THIRD_PARTY.md` inicial, medición en `docs/perf-history.md`. Verificación final: 31 tests Rust + 29 de frontend, clippy/fmt/Biome/tsc limpios. Vitest usa `pool: "threads"` (los workers por proceso agotaban el tiempo de arranque en esta máquina). Presupuestos: todo dentro salvo el arranque en esta máquina con HDD (ver Bloqueos); la parte de la interfaz (175 ms) está en presupuesto, así que la fase 1 avanza.

## Fase 1 — MVP
- [x] T1.1 — 2026-09-24 — `sonora-ytm`: transporte Innertube (WEB_REMIX desde `resources/innertube-clients.json`, sobrescribible en `<app_data>`), visitor id de `responseContext`, 2 reintentos con backoff en red/5xx y `Retry-After` en 429; helpers `nav!`/`nav_str!` y parser de runs por endpoints; `search` con 6 filtros + continuación, `suggestions` (consultas + elementos); caché SWR sobre `api_cache` (`KvCache`, escritura diferida, purga a los 7 días). Comandos `ytm_search`/`ytm_suggestions`; `hl`/`gl` de ajustes de región o del sistema (`sys-locale`). `scripts/record-fixtures.mjs` + 10 fixtures; 9 tests de fixtures y test real `#[ignore]` en verde. Spec actualizada con el layout observado (itemSection por elemento, perfiles como destacado).
- [x] T1.2 — 2026-09-24 — `sonora-resolver`: caché (memoria + `stream_urls` vía `StreamStore`, válida si quedan > 30 min), ruta rápida Innertube `player` con clientes del JSON (`visionos` → `android_vr` → `ios`) y visitor id por host, selección de itag (140→141; Opus 251→141→140), `loudnessDb`, caducidad desde `expire`; salud por cliente (5 fallos → 1 h, todos → 24 h) con reloj inyectable y latencias EMA; gestor de yt-dlp (release oficial + SHA-256, `-U` semanal, sin consola) y ruta de respaldo `-J`. Comandos `tools_status`, `tools_update`, `diagnostics`; mantenimiento de yt-dlp 10 s después del arranque. Aceptación verificada con red: 10 vídeos (5 canciones, 5 videoclips) por la ruta rápida en ~140 ms cada uno y descargables por rangos; respaldo con yt-dlp forzado OK. Fixtures `player_*` con IP anonimizada.
- [x] T1.3 — 2026-09-24 — `sonora-audio`: symphonia 0.6 (AAC/M4A, MP3, FLAC, OGG, WAV), rubato 5 (sinc asíncrono, recorte exacto del último bloque), cpal 0.18 (f32/i16/i32/u16) tras un ring buffer `rtrb` de 200 ms; callback sin asignaciones ni locks con rampa de 10 ms, conteo de frames y vaciado por generación; `HttpRangeSource` (rangos ≤ 10 MB, mapa de bloques, sigue los seeks); `FileSource`; eventos de estado/posición a 4 Hz; reapertura del dispositivo tras error. 19 tests (rampa, render, seek ±200 ms, fuente HTTP con servidor local, remuestreo, motor con salida nula). Aceptación en dispositivo real con `examples/play_youtube.rs`: stream 343 ms clic→sonido, seek a 60 s, pausa/reanudación, archivo 22 ms.
- [x] T1.4 — 2026-09-24 — Estado en Rust (`src-tauri/src/player`): cola pura con contexto + cola del usuario, historial, shuffle (Fisher-Yates conservando la actual; nueva permutación por vuelta), repeat off/all/one; orquestador con motor + resolutor + archivos locales, reintento con URL nueva (3), precarga de 2, registro de escuchas/saltos en `plays`, persistencia debounce 2 s + al salir y restauración en pausa sin abrir el dispositivo. 19 comandos `player_*`/`queue_*`, eventos `player-state-changed`/`queue-changed`, canal de posición 4 Hz; store `src/stores/player.ts` con interpolación. `library`: `upsert_tracks`, `record_play`, `app_state`. 21 tests de cola (todos los casos de next/previous con shuffle y repeat).
- [x] T1.5 — 2026-09-24 — `sonora-cache`: caché de audio (completos + cabeceras de 256 KB, índice JSON en memoria, LRU con bonificación y pin), caché de imágenes y protocolo `sonora://img` + `sonora://art/{blur,palette}` (base64url de la URL, tamaños 64–1024, `Cache-Control: immutable`). Motor: trait `SourceCache` (siembra de cabecera + guardado al completar); reproductor: archivo cacheado primero y precarga de cabecera de las 2 siguientes. symphonia sin APE/ID3v1 (el probe leía el final del stream: 340 → 2 ms). Aceptación: siguiente precargada **16 ms** clic→sonido (techo 100 ms) medido en dispositivo real; imágenes servidas desde disco en la segunda visita (test con servidor local). `src/lib/images.ts` para la interfaz.
- [x] T1.6 — 2026-09-24 — Slots base (`src/components/base`) usados como reserva por el registro: botones de transporte, barra de progreso con arrastre, volumen, carátula vía `sonora://img`, fila de pista, tarjetas, menú contextual accesible, pestañas, toasts. `TrackList` virtualizada (`@tanstack/solid-virtual`, patrón listbox con `aria-activedescendant`, selección múltiple con Ctrl/Mayús, teclado, arrastrar a la cola, paginación al final); test de 10 000 pistas con < 100 filas en el DOM y ruta `/dev/list` solo en desarrollo. Barra de reproducción con posición suavizada por rAF, panel de cola (reordenar arrastrando, quitar, vaciar, soltar pistas), búsqueda con autocompletado (150 ms), filtros, resultado destacado y resultados locales (`lib_search` sobre FTS5 con bm25). La ventana se maximiza si no cabe en el área de trabajo (pantallas de 1366×768). Verificado por el usuario en la app: búsqueda y reproducción funcionan.
- [x] T1.7 — 2026-09-24 — `sonora-ytm`: `get_artist` (carruseles clasificados por tipo de elemento, no por títulos traducidos; enlaces a discografía, playlist de canciones, semillas de radio y aleatorio), `get_artist_albums`, `get_album`, `get_playlist` + continuación, `get_watch_playlist` (radio y continuación); parser `musicTwoRowItemRenderer`; caché 24 h artista/álbum y 6 h playlists; 6 fixtures nuevas y 5 tests. Hallazgo: los tokens de continuación solo valen con el mismo visitor id, así que ahora se persiste en `api_cache` (y la interfaz descarta páginas duplicadas). `library::collection`: guardar álbum y seguir artista. Vistas de artista, álbum y playlist remota con reproducir en orden, aleatorio, radio, guardar/seguir, "mostrar todo" de la discografía y paginación; "Iniciar radio" en el menú de pista; slot `PageHeader` base. Verificado por el usuario en la app: artista → álbum → reproducir.
- [x] T1.8 — 2026-09-25 — `library`: me gusta (con bonificación de 30 días en la caché de audio), historial (`recent_plays`), álbumes guardados y artistas seguidos, consultas por rangos (`tracks_range`/`tracks_count` con filtros me gusta/descargadas/locales/artista/álbum/texto FTS y 6 órdenes; primero se paginan `rowid` y luego se construyen solo las filas visibles), playlists locales con índice fraccional (añadir en posición, mover = 1 UPDATE, renumerado leyendo antes de escribir cuando el hueco < 1e-9), duplicar, fijar, orden de la barra lateral, portada personalizada (`sonora://…/cover/<archivo>`, JPEG 600 px recortado en la interfaz) y guardar playlists remotas como copia local. Migración 002 con índices de orden; test de migración sobre una base con datos. Evento `library-changed` para refrescar todas las vistas. Benchmarks criterion (10 000 pistas): FTS 2,4 ms (techo 10), rango de 100 filas 0,6–0,8 ms (techo 5; antes de paginar por rowid eran 52 ms), mover ítem 0,1 ms (techo 1). Interfaz: playlists en la barra lateral (crear, soltar pistas, arrastrar para reordenar, menú), vistas Biblioteca (pestañas, orden, filtros), Me gusta y playlist local (editar, reordenar arrastrando, soltar, quitar), historial básico, corazón en filas y barra de reproducción, menú «Añadir a playlist…» y «Me gusta». Verificado por el usuario en la app.
- [x] T1.9 — 2026-09-25 — `sonora-downloads`: rutas de destino saneadas (`<Artista del álbum>/<Álbum>/<NN> - <Título>.m4a`, `Sencillos` sin álbum, nombres reservados de Windows), descarga por rangos de 10 MB con reanudación desde el `.part`, etiquetas con `lofty` (título, artistas, artista del álbum, álbum, pista, año, carátula 1024 px; WebP convertido a JPEG). `library::downloads`: cola persistente (migración 003: número de pista, artista del álbum, colección; `keep_downloaded` en playlists), `running` → `queued` al arrancar. Orquestador en la app: concurrencia de ajustes (1–6), copia desde la caché de audio si está completa, URL caducada → nueva resolución (3 intentos), progreso agrupado cada 500 ms, modo sin conexión (el reproductor no toca la red; las descargas esperan). Interfaz: vista Descargas, «Descargar» en menú, álbum, playlist remota y local («mantener descargada»), insignia en filas. Verificado a mano: descarga real de 3,7 MB en 185 ms con etiquetas y carátula leídas por el Explorador de Windows. Solo M4A en F1 (Opus/MP3 necesitan ffmpeg, F2). Aceptación verificada por el usuario en la app (reanudar tras cerrar, etiquetas, reproducción sin red).
- [x] T1.10 — 2026-09-26 — `sonora-integrations::media`: sesión `souvlaki` (SMTC/MPRIS/Now Playing) en un hilo propio con canal de actualizaciones; publica título, artistas, álbum, carátula (`file://` de la caché de imágenes, 512 px), duración, estado y posición; recibe play/pausa/alternar/siguiente/anterior/seek. El reproductor expone observadores en proceso (evita deserializar eventos). Atajos de la app con la tabla de la spec, sección de ajustes `shortcuts` (sobrescrituras + globales on/off), ignorados al escribir; atajos globales opcionales con `tauri-plugin-global-shortcut` (desactivados por defecto). Verificado en la app: el widget de Windows muestra la pista con carátula y la tecla multimedia real (simulada con `keybd_event`) pausa la reproducción. Decisión del usuario: priorizar PC; no bloquearse en detalles de integración con el SO; sin app móvil instalable.
- [x] T1.11 — 2026-09-26 — Ahora suena a pantalla completa (portada grande sobre fondo desenfocado de `sonora://art/blur`, controles, me gusta, siguientes en cola), inicio mínimo (saludo, accesos rápidos a Me gusta y playlists, escuchado recientemente, álbumes y artistas), ajustes de F1 (idioma, tema, calidad con modo ahorro = itag 139, dispositivo de salida con lista real vía cpal, carpeta de descargas con selector del sistema y concurrencia, límites/uso/vaciado de cachés, modo sin conexión, región, tabla de atajos editable y globales, yt-dlp y diagnóstico) y aviso legal en el primer arranque (bandera en `app_state`). Verificado en la app: aviso legal, inicio, cambio de idioma en vivo, lista de dispositivos, atajo Ctrl+Shift+N a Ahora suena. Pendiente menor: el selector de carpeta no se probó a mano (abre un diálogo del sistema).
- [x] T1.12 — 2026-09-26 — Neo según su ficha: Bricolage Grotesque + Onest variables incluidas en el tema (woff2 latin/latin-ext, OFL, emitidas por Vite como archivos, sin red), escala tipográfica y títulos con tracking −0,02em, acento dinámico por canción (`useDynamicAccent`, paleta calculada en Rust, solo temas con `wantsPalette`; los elementos pequeños transicionan su color 600 ms), campo de color de cabecera de 320 px con la imagen pre-desenfocada al 60 % y aparición por opacidad, PlayButton de 48 px en acento, barra de progreso que crece a 6 px, número de fila que se convierte en play al pasar el ratón, una sola sombra para menús y diálogos. Capturas revisadas: inicio, búsqueda, artista, ajustes y ahora suena.
- [x] T1.13 — 2026-09-26 — Esqueleto `editorial` (cuadrícula visible con huecos de 1 px: marca y búsqueda arriba, navegación, contenido, reproductor abajo, panel opcional) y tema Brutal completo: Archivo variable (wdth 125) + IBM Plex Mono incluidas, bordes de 3 px, radios 0, sombras duras que se levantan y se hunden, títulos de 64–160 px, botones de texto (PLAY/PAUSA/ANT/SIG/ALEATORIO/REPETIR), barra de 28 px con el tiempo dentro, portadas en gris con color al pasar el ratón y en la pista activa, tabla con celdas bordeadas y números de 28 px, fila activa amarilla, enlaces HTML por defecto en el contenido, voz seca por idioma (`manifest.voice.es/en`) y el sello GUARDADO/DESCARGADO (−8°, 700 ms, legible también con movimiento reducido). Selector de temas en ajustes con vista previa. Los estilos de componentes compartidos pasaron de `classic.css` a `base.css` (el reproductor se rompía en otro esqueleto). Medido en la app (dev): Neo → Brutal 219 ms en frío, Brutal → Neo 97 ms y 73 ms, sin perder la vista ni la reproducción. Capturas en `docs/themes/screenshots/`.
- [x] T1.14 — 2026-09-26 — `pnpm perf` con biblioteca sembrada de 10 000 pistas (`crates/library/examples/seed.rs`) y una serie de sondeos por tema (Neo y Brutal). Todo dentro de los techos salvo el arranque total, que es el bloqueo ya registrado (WebView2 desde HDD; la parte de interfaz es 176–194 ms). Arreglos: fuentes solo con subconjunto latino (Brutal pasaba de 150 KB), el script contaba las fuentes como JS+CSS del tema. Accesibilidad por teclado revisada vista por vista: foco visible global, Alt+↑/↓ para reordenar filas de playlist y entradas de la cola, «Mover arriba/abajo» en el menú de playlists de la barra lateral (alternativas al arrastre); el resto (listas, menús, diálogos, controles, búsqueda, ajustes) ya era navegable. Pendiente de medir a mano: scroll a 60 fps con traza de rendimiento en cada tema; RAM reproduciendo (requiere red en el sondeo).

## Fase 2 — Reproductor completo
- [ ] T2.1 Gapless y crossfade
- [ ] T2.2 Normalización
- [ ] T2.3 EQ, velocidad, temporizador
- [ ] T2.4 Soporte Opus
- [ ] T2.5 Autoplay radio, aleatorio inteligente, preferir audio
- [ ] T2.6 SponsorBlock
- [ ] T2.7 Letras
- [ ] T2.8 Scrobbling
- [ ] T2.9 Inicio y mixes
- [ ] T2.10 Explorar
- [ ] T2.11 Historial y paleta de comandos
- [ ] T2.12 Carpetas y archivos locales
- [ ] T2.13 Sesión de YouTube Music
- [ ] T2.14 Playlists inteligentes
- [ ] T2.15 Duplicados y fusión
- [ ] T2.16 Exportar/importar playlists
- [ ] T2.17 ffmpeg, Opus/MP3, letras incrustadas
- [ ] T2.18 Gestor de almacenamiento
- [ ] T2.19 Reproductor mini
- [ ] T2.20 Tema Punk Zine
- [ ] T2.21 Tema Ma
- [ ] T2.22 Tema Terminal
- [ ] T2.23 Esqueleto console + Hi-Fi
- [ ] T2.24 Tema Suizo
- [ ] T2.25 Cierre de fase

## Fase 3 — Sincronización y pulido
- [ ] T3.1 Emparejador y base de sync
- [ ] T3.2 Proveedor YouTube Music interno
- [ ] T3.3 Proveedor Spotify
- [ ] T3.4 Proveedor YouTube Data API
- [ ] T3.5 Trabajos y vista Sincronizar
- [ ] T3.6 Esqueleto windows + Win95
- [ ] T3.7 Tema Vaporwave
- [ ] T3.8 Tema Aurora
- [ ] T3.9 Estadísticas y Wrapped
- [ ] T3.10 Discord Rich Presence
- [ ] T3.11 AcoustID y MusicBrainz
- [ ] T3.12 Modo video
- [ ] T3.13 Backup y restauración
- [ ] T3.14 Instaladores y actualizador
- [ ] T3.15 THIRD_PARTY.md completo
- [ ] T3.16 Cierre final

## Fase 4 — Android (añadida por decisión del usuario, 2026-09-26)
- [ ] T4.1 Toolchain Android y compilación
- [ ] T4.2 Audio en Android
- [ ] T4.3 Resolución de streams sin yt-dlp
- [ ] T4.4 Servicio de reproducción en segundo plano
- [ ] T4.5 Banner en pantalla de bloqueo y notificación multimedia
- [ ] T4.6 Widgets de la pantalla de inicio
- [ ] T4.7 Interfaz táctil (shell mobile)
- [ ] T4.8 Todas las funciones en Android
- [ ] T4.9 Rendimiento en Android
- [ ] T4.10 Empaquetado APK/AAB

## Bloqueos
- **Arranque por encima del techo de 800 ms en esta máquina (decisión del usuario).** La mediana es 2.8 s: 2.66 s los consume la creación de la ventana con WebView2 (lanzar Edge embebido) y solo 175 ms nuestra interfaz. El repo, el binario y el perfil de WebView2 están en D:, que es un **disco duro mecánico**; en una instalación normal irían en C: (SSD). Opciones: (a) permitir una medición temporal con binario y perfil en C: para tener la cifra realista, (b) aceptar el presupuesto de arranque solo para la parte controlable (interfaz ≤ 300 ms) en esta máquina, (c) medir en otra máquina de referencia. No bloquea el desarrollo de la fase 1.

## Deuda
- Radio infinita: `get_watch_playlist` devuelve continuación, pero el reproductor aún no pide más pistas al acabarse la cola de radio.
- Variantes de imagen `ascii`, `duotone` y `blob` pendientes (con los temas Terminal, Punk y Aurora).
- La bonificación de la caché de audio se alimenta con me gusta; falta con número de reproducciones.
- Reapertura del dispositivo de audio tras desconectarlo: implementada pero no probada con hardware real.
- `api_cache` guarda JSON sin comprimir (la spec sugiere zstd): medir tamaño real antes de añadir la dependencia.
- `tracks_fts` depende del rowid implícito de `tracks`: si algún día se usa `VACUUM`, reconstruir el índice (`INSERT INTO tracks_fts(tracks_fts) VALUES('rebuild')`).
