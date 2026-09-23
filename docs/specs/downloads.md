# Spec: descargas (`crates/downloads`)

## Cola
- Trabajos persistidos en la tabla `downloads`. Al arrancar, los `running` pasan a `queued` y se reanudan.
- Concurrencia por defecto: 3 (configurable 1–6).
- Operaciones: descargar pista, álbum, playlist completa (y "mantener sincronizada": las pistas nuevas de la playlist se descargan solas), pausar, reanudar, cancelar, reintentar fallidas.
- Eventos: `downloads://progress` agrupado cada 500 ms (no un evento por bloque).

## Proceso de cada trabajo
1. Resolver la URL (`resolver`).
2. Si la pista ya está completa en la caché de audio en el formato pedido, copiarla en lugar de descargar.
3. Descargar por rangos de ≤ 10 MB a un archivo temporal, con reanudación por offset.
4. Conversión según formato:
   - **M4A (por defecto, F1):** sin conversión si el stream es AAC en MP4. Sin ffmpeg.
   - **Opus (F2):** el stream es WebM/Opus → remux a `.opus` (Ogg) con ffmpeg (`-c:a copy`).
   - **MP3 (F2):** transcodificación con ffmpeg (`-c:a libmp3lame -q:a 0`). Avisar en la interfaz de que implica pérdida de calidad.
5. Etiquetar con `lofty`: título, artistas, artista del álbum, álbum, número de pista y disco (si se conoce por la página del álbum), año, carátula JPEG 1024 px incrustada, letra sin sincronizar (F2). Letra sincronizada como archivo `.lrc` al lado (F2).
6. Mover al destino: `<carpeta de descargas>/<Artista del álbum>/<Álbum>/<NN> - <Título>.<ext>`, o `<Artista>/Sencillos/<Título>.<ext>` si no hay álbum. Nombres saneados para todos los sistemas de archivos.
7. Actualizar `tracks.download_path` y calcular loudness EBU R128 en segundo plano.

## ffmpeg
- Solo se descarga cuando el usuario elige Opus o MP3 por primera vez, con confirmación y el tamaño indicado.
- Fuentes de builds estáticas oficiales o reconocidas por plataforma (documentar en `THIRD_PARTY.md` la URL y la licencia). Verificar hash si la fuente lo publica.
- Ubicación: `<app_data>/bin/ffmpeg(.exe)`.

## Modo offline
- Ajuste "modo offline": la interfaz solo muestra contenido descargado o local, y el resolutor no toca la red.
- Detección automática de falta de conexión: las vistas remotas muestran la caché si existe o un estado vacío con acceso a descargas.
- Las pistas con `download_path` siempre se reproducen desde el archivo, con o sin conexión.

## Enriquecimiento de metadatos (F3)
- Opcional por pista o en lote: huella con `rusty-chromaprint` → consulta a AcoustID (requiere clave de API gratuita del usuario) → MusicBrainz para ISRC, número de pista, fecha exacta, sello. Respetar el límite de 1 petición por segundo de MusicBrainz con un `User-Agent` identificativo.
