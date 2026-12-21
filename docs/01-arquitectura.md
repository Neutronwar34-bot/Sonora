# Arquitectura

## Visión general

```
┌──────────────────────────────────────────────────────────────┐
│  Interfaz (SolidJS en WebView)                               │
│  shells/ (4 esqueletos) · themes/ (10 pieles) · views/       │
│  stores headless (player, queue, library, search, settings)  │
└───────────────▲──────────────────────────┬───────────────────┘
      eventos y │ Channels                 │ comandos (invoke)
┌───────────────┴──────────────────────────▼───────────────────┐
│  src-tauri (app): comandos IPC, estado global, protocolos    │
│  sonora://img  sonora://art                                  │
├──────────────────────────────────────────────────────────────┤
│  crates/                                                      │
│  audio      motor de audio (decode, DSP, salida)             │
│  ytm        cliente Innertube de YouTube Music               │
│  resolver   URLs de streams (Innertube → yt-dlp)             │
│  library    SQLite: biblioteca, playlists, historial         │
│  cache      audio LRU, imágenes, URLs                        │
│  downloads  descargas, etiquetado, ffmpeg                    │
│  sync       Spotify, YouTube Data API, emparejado            │
│  integrations  letras, SponsorBlock, scrobbling, Discord,    │
│                controles del SO                              │
│  common     tipos compartidos, errores, HTTP, rutas          │
└──────────────────────────────────────────────────────────────┘
```

## Principios

1. **La interfaz es tonta.** Envía intenciones (`player_play_track`, `queue_add`...) y renderiza el estado que Rust le envía. No calcula nada costoso ni guarda datos de dominio.
2. **Rust es la fuente de verdad** del estado del reproductor y de la cola. La interfaz tiene una copia reactiva que se actualiza por eventos.
3. **Cada crate es independiente y testeable** sin Tauri. `src-tauri` solo cablea crates con IPC.
4. **Lo externo es frágil y se aísla.** Todo lo que habla con YouTube pasa por `ytm` y `resolver`, con respaldo, reintentos y fixtures.
5. **Offline primero para lo propio.** Biblioteca, playlists e historial funcionan sin red. Lo remoto se cachea.

## Flujos principales

### Reproducir una canción
1. La interfaz llama `player_play({ source, index })` donde `source` es la lista de la que se reproduce (playlist, álbum, búsqueda, radio).
2. `src-tauri` construye la cola en el estado del reproductor y pide a `resolver` la URL del track (primero caché de URLs, luego Innertube, luego yt-dlp).
3. `audio` abre la fuente: si el audio está en `cache` o descargado, lee el archivo; si no, `HttpRangeSource` hace streaming por rangos y va escribiendo en la caché.
4. Mientras suena, el reproductor resuelve y pre-carga las 2 siguientes (primeros 10 s de audio).
5. Eventos hacia la interfaz: `player://state` (cambios), posición por Channel a 4 Hz, niveles a 30 Hz solo si un tema los pide.
6. Al pasar 30 s (o la mitad), se registra la escucha en `history` y se envía a scrobbling.

### Buscar
1. Mientras se escribe: consulta FTS5 local (biblioteca) en < 10 ms y autocompletado remoto con debounce de 150 ms.
2. Al confirmar: `ytm::search` con el filtro activo. Los resultados se guardan en caché de 10 min por consulta+filtro.

### Descargar
1. `downloads` encola trabajos persistidos en SQLite (se reanudan tras reiniciar).
2. Cada trabajo: resolver URL → descarga por rangos → (convertir con ffmpeg si el formato lo pide) → etiquetar con `lofty` → mover al destino → marcar la pista como descargada.

## Decisiones técnicas (registro)

| # | Decisión | Motivo |
|---|---|---|
| D1 | Tauri 2 en lugar de Electron | Binario de ~10 MB, RAM muy inferior, núcleo nativo en Rust |
| D2 | SolidJS en lugar de React | Sin DOM virtual, reactividad fina, bundle diminuto |
| D3 | Audio nativo en Rust (symphonia + cpal) en lugar de `<audio>` en el WebView | Gapless, crossfade, EQ y normalización precisos; sin coste en el hilo de la interfaz |
| D4 | Innertube directo + yt-dlp de respaldo | Innertube es rápido (300–500 ms); yt-dlp es robusto cuando YouTube cambia |
| D5 | yt-dlp y ffmpeg descargados en tiempo de ejecución, no empaquetados | Se pueden actualizar sin reinstalar la app; ffmpeg solo se descarga si se usa |
| D6 | M4A/AAC como formato por defecto (F1), Opus en F2 | symphonia decodifica AAC de forma nativa; Opus requiere libopus |
| D7 | Imágenes servidas por protocolo propio `sonora://` | Evita pasar binarios por IPC en base64; el WebView las cachea y decodifica fuera del hilo principal |
| D8 | Tipos IPC generados desde Rust (`tauri-specta`) | Un único contrato; errores de tipos en compilación |
| D9 | Temas = esqueleto + piel, cargados bajo demanda | 10 estéticas distintas sin 10 apps; los temas inactivos no ocupan memoria |
| D10 | Configuración de clientes Innertube en JSON externo | Se actualiza cuando YouTube cambia, sin recompilar |
| D11 | Versión web (2026-12-21, para probar y para meterla en RASTER): la misma interfaz con `@tauri-apps/api` sustituido por un núcleo en el navegador (`web/`), los parsers de `crates/ytm` compilados a WebAssembly (`crates/ytm-wasm`) y un servidor mínimo que solo reenvía a Innertube y pasa el audio | Una sola interfaz y un solo código para leer YouTube; el servidor no interpreta nada. `sonora-common` (feature `native`) y `sonora-ytm` (feature `net`) separan la red de los tipos y parsers, activadas por defecto en escritorio. Detalle en `web/README.md` |

## Estructura del repositorio

Ver `02-stack-y-convenciones.md`.
