# Spec: playlists avanzadas, exportación e importación

## Playlists inteligentes (F2)
Reglas en JSON guardadas en `playlists.smart_rules`:

```json
{
  "match": "all",
  "rules": [
    { "field": "artist", "op": "contains", "value": "radiohead" },
    { "field": "duration_ms", "op": "gt", "value": 240000 },
    { "field": "play_count", "op": "lt", "value": 3 },
    { "field": "liked", "op": "is", "value": true },
    { "field": "added_at", "op": "in_last_days", "value": 30 }
  ],
  "sort": { "field": "last_played_at", "dir": "asc" },
  "limit": 100
}
```

- Campos: title, artist, album, year, duration_ms, play_count, skip_count, liked, downloaded, kind, added_at, last_played_at.
- Operadores según tipo: is, is_not, contains, not_contains, starts_with, gt, lt, between, in_last_days, not_in_last_days.
- Se traducen a SQL con parámetros enlazados (nunca concatenación de texto). Se evalúan al abrir la playlist y se cachean hasta que cambie la biblioteca.
- Editor visual en la interfaz con vista previa en vivo del número de coincidencias.

## Duplicados y fusión (F2)
- Duplicado exacto: mismo `track_id` en la playlist.
- Duplicado probable: título normalizado y artista principal iguales con duración ±3 s (misma normalización que `sync.md`).
- Acciones: listar, quitar duplicados exactos de una vez, revisar los probables uno por uno.
- Fusionar: crear una playlist nueva con la unión de varias (sin duplicados, en orden de la primera y luego las siguientes).

## Exportación (F2)
Formatos:

**M3U8** (UTF-8):
```
#EXTM3U
#PLAYLIST:Nombre
#EXTINF:245,Artista - Título
/ruta/al/archivo.m4a                                   ← si está descargada o es local
https://music.youtube.com/watch?v=VIDEO_ID             ← si no
```
Opción: rutas relativas a la ubicación del archivo exportado.

**XSPF**: `<playlist><title/><trackList><track><location/><title/><creator/><album/><duration/><identifier>https://music.youtube.com/watch?v=...</identifier></track></trackList></playlist>`.

**CSV**: columnas `title,artists,album,duration_s,video_id,isrc,url,added_at`. Separador coma, UTF-8 con BOM (Excel lo abre bien).

**JSON** (formato propio, completo y re-importable sin pérdidas):
```json
{ "format": "sonora.playlist.v1", "name": "...", "description": "...", "exported_at": "ISO-8601",
  "tracks": [{ "video_id": "...", "title": "...", "artists": ["..."], "album": "...", "duration_ms": 0, "isrc": null, "added_at": "ISO-8601" }] }
```

Exportación masiva: todas las playlists en un ZIP.

## Importación (F2)
- M3U/M3U8, XSPF, CSV y JSON propio.
- Entradas con URL de YouTube o `video_id`: importación directa.
- Entradas con ruta local: se vincula el archivo como pista local.
- Entradas solo con título/artista (por ejemplo, CSV exportados de otras herramientas como Exportify): se pasan por el emparejador de `sync.md` contra YouTube Music, con la misma pantalla de revisión.
