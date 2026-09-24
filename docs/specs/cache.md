# Spec: caché (`crates/cache`)

## Caché de audio
- Directorio: `<cache_dir>/audio/`. Archivo por pista: `<video_id>.<ext>`, más `<video_id>.<ext>.part` mientras está incompleto, con un mapa de bloques descargados en `<video_id>.map` (bitmap de bloques de 256 KB).
- Límite configurable (por defecto 2 GB; opciones 500 MB–20 GB o sin límite).
- Política de expulsión: LRU ponderado. Puntuación = último acceso, con bonificación para pistas con me gusta o muy reproducidas. Nunca se expulsan descargas (esas viven en la carpeta de descargas, no en la caché).
- Índice en memoria (cargado al arrancar desde un archivo `index.bin`) + reescritura periódica. No usar SQLite para cada acceso de caché.
- Precarga: `prefetch_head(video_id, bytes = ~10 s de audio)`.

## Caché de imágenes
- Protocolo `sonora://img/<sha1-url>?s=<px>` registrado en Tauri (`register_asynchronous_uri_scheme_protocol`).
- En caché: si existe `<cache_dir>/img/<hash>_<px>.<ext>`, se sirve con `Cache-Control: max-age=31536000, immutable`.
- Si no: se construye la URL remota con el tamaño pedido (sufijo `=wN-hN` o variante de `i.ytimg.com`), se descarga, se guarda y se sirve. Tamaños normalizados: 64, 128, 256, 512, 1024 (se redondea hacia arriba).
- Variantes derivadas bajo `sonora://art/`:
  - `blur/<hash>`: 64 px, desenfoque gaussiano, para fondos (Aurora, Neo).
  - `ascii/<hash>?w=48`: arte ASCII para el tema Terminal (texto, por luminancia con la rampa ` .:-=+*#%@`).
  - `palette/<hash>`: JSON con 3–5 colores dominantes (k-means sobre 32×32) para el acento dinámico de Neo.
  - `duotone/<hash>?a=<hex>&b=<hex>`: portada en duotono de dos colores (tema Punk Zine).
  - `blob/<hex>`: mancha de gradiente radial desenfocado de 128 px en un color (tema Aurora).
- Todas las variantes se generan una vez, en un hilo de trabajo, y se guardan en disco como el resto de imágenes.
- Límite de caché de imágenes: 500 MB, LRU.

## Implementación F1 (T1.5)
- **Audio:** se guardan archivos completos y **cabeceras** (`<id>.<ext>.part` con los primeros 256 KB, ~16 s a 128 kbps). No hay `.map` de bloques: solo se persisten prefijos y archivos completos (los huecos de un seek no se guardan). El índice es `index.json`, en memoria y volcado al salir. Ids limitados a `[A-Za-z0-9_-]` (sin rutas relativas).
- La pista en curso se fija (`pin`) y no se expulsa. La bonificación de la puntuación está disponible (`set_bonus`), pero aún no se alimenta con "me gusta"/reproducciones (T1.8).
- El motor recibe la caché mediante el trait `SourceCache`: siembra la cabecera en `HttpRangeSource` (arranque sin red) y guarda el archivo cuando la descarga termina. El reproductor usa directamente el archivo completo si existe y, al empezar una pista, resuelve y descarga la cabecera de las 2 siguientes.
- **Importante:** symphonia se compila sin los lectores de etiquetas APE/ID3v1. Esas etiquetas están al final del archivo y el probe esperaba a descargar el último bloque (340 ms → 2 ms al quitarlos).
- Medido (máquina de desarrollo): siguiente pista con cabecera precargada **16 ms** de "siguiente" a sonando; sin cabecera ~335 ms; primera pista ~250 ms (abre el dispositivo). `crates/audio/examples/next_latency.rs` repite la medición.
- **Imágenes:** la ruta es `img/<base64url(url)>?s=<px>` (sin registro hash→URL); el archivo en disco se nombra con SHA-256 truncado. En Windows el WebView usa `http://sonora.localhost/...` (`src/lib/images.ts`). Variantes implementadas: `blur` y `palette` (con `accent` ajustado a L* 70–75 y dentro de la gama sRGB). `ascii`, `duotone` y `blob` se añadirán con los temas que las usan (Terminal, Punk, Aurora). LRU por fecha de modificación (se toca al servir).

## Caché de respuestas API y de URLs
Ver `library.md` (`api_cache`, `stream_urls`). Limpieza de expirados al arrancar (en segundo plano) y cada 6 h.

## Gestor de almacenamiento (F2)
Pantalla en ajustes con uso por categoría (caché de audio, imágenes, descargas, base de datos), botones para vaciar cada caché y cambiar límites.
