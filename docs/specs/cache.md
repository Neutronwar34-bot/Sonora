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

## Caché de respuestas API y de URLs
Ver `library.md` (`api_cache`, `stream_urls`). Limpieza de expirados al arrancar (en segundo plano) y cada 6 h.

## Gestor de almacenamiento (F2)
Pantalla en ajustes con uso por categoría (caché de audio, imágenes, descargas, base de datos), botones para vaciar cada caché y cambiar límites.
