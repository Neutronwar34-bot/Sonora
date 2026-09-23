# Spec: integraciones (`crates/integrations`)

## Controles del sistema operativo (F1)
- `souvlaki`: SMTC en Windows, MPRIS en Linux, MediaRemote/Now Playing en macOS.
- Publica: título, artista, álbum, carátula (URL `file://` del archivo en la caché de imágenes), duración, posición, estado.
- Recibe: play, pausa, alternar, siguiente, anterior, seek, detener.
- Atajos globales con `tauri-plugin-global-shortcut` (configurables; desactivados por defecto salvo las teclas multimedia).

## SponsorBlock (F2)
- API con privacidad por prefijo de hash: `GET https://sponsor.ajay.app/api/skipSegments/<primeros 4 hex de sha256(videoId)>?categories=["music_offtopic"]` y filtrar localmente por el `videoID`.
- Solo se aplica a pistas `video` (OMV/UGC); las `song` (ATV) no lo necesitan.
- Segmentos en caché 7 días. El motor de audio recibe los rangos y salta al llegar (con fundido de 150 ms).
- Ajuste: activado, categorías (por defecto `music_offtopic`; opcionales `sponsor`, `selfpromo`, `intro`, `outro`), mostrar aviso al saltar.

## Letras (F2)
Orden de fuentes:
1. **LRCLIB**: `GET https://lrclib.net/api/get?artist_name=&track_name=&album_name=&duration=` (duración en segundos). Si no hay resultado, `GET /api/search?q=`. Enviar un `User-Agent` que identifique la app (`Sonora/<versión> (uso personal)`). Devuelve `syncedLyrics` (LRC) y `plainLyrics`.
2. **YouTube Music**: pestaña de letras vía `get_watch_playlist` → `get_lyrics` (normalmente sin sincronizar).
3. Archivo `.lrc` junto a una pista local o descargada.

- Parser LRC con soporte de `[mm:ss.xx]`, múltiples marcas por línea y `[offset:]`.
- Vista de letras: línea activa resaltada, desplazamiento suave, clic en una línea para saltar a ese momento, ajuste manual de desfase (±5 s) guardado por pista.
- Caché en SQLite (tabla `lyrics`, migración F2).

## Scrobbling (F2)
- **Last.fm**: autenticación de escritorio con API key y secret del usuario, `track.updateNowPlaying` al empezar y `track.scrobble` cuando se cumple la regla oficial (pista > 30 s, reproducida ≥ 50% o ≥ 4 min). Firma `api_sig` MD5 según la documentación de Last.fm.
- **ListenBrainz**: token del usuario, `POST https://api.listenbrainz.org/1/submit-listens` con `listen_type` `playing_now` y `single`.
- Cola persistente para scrobbles sin conexión; envío por lotes al volver la red.

## Discord Rich Presence (F3)
- Crate `discord-rich-presence`. Muestra "Escuchando {título} de {artista}", carátula por URL pública de la miniatura, tiempo restante.
- Desactivado por defecto; se desconecta si Discord no está abierto sin generar errores repetidos.
