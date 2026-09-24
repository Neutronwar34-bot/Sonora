# Spec: cliente de YouTube Music (`crates/ytm`)

## Objetivo
Acceder al catálogo de YouTube Music (búsqueda, artistas, álbumes, playlists, radio, inicio, listas, letras, biblioteca con sesión) mediante la API interna Innertube, de forma rápida y resistente a cambios.

## Transporte
- Base: `https://music.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false`, método POST, JSON.
- Cuerpo con `context.client`: `clientName: "WEB_REMIX"`, `clientVersion` (tomado de `resources/innertube-clients.json`), `hl` (idioma) y `gl` (país).
- Cabeceras: `Content-Type: application/json`, `Origin` y `Referer` de music.youtube.com, `User-Agent` de navegador de escritorio, `X-Goog-Visitor-Id` (obtenido en la primera respuesta y reutilizado).
- Con sesión: cookies del usuario y cabecera `Authorization: SAPISIDHASH <ts>_<sha1(ts + " " + SAPISID + " " + origin)>`. Consultar ytmusicapi para el formato exacto vigente.
- Un único `reqwest::Client` compartido; timeout de 8 s; 2 reintentos con backoff exponencial en errores de red o 5xx; nunca reintentar 4xx salvo 429 (respetar espera).

## Endpoints y operaciones

| Operación | Endpoint | Notas |
|---|---|---|
| `search(query, filter)` | `search` | filtros: songs, videos, albums, artists, playlists (community/featured). Los `params` de filtro son cadenas base64 fijas: tomarlas de ytmusicapi (`get_search_params`). Paginación con `continuation`. |
| `search_suggestions(query)` | `music/get_search_suggestions` | autocompletado |
| `get_home()` | `browse` con `browseId: "FEmusic_home"` | estanterías (shelves); paginación por `continuation` |
| `get_artist(channel_id)` | `browse` | top canciones, álbumes, sencillos, videos, artistas similares |
| `get_artist_albums(channel_id, params)` | `browse` | lista completa de álbumes/sencillos |
| `get_album(browse_id)` | `browse` | pistas, año, carátula, duración; `audioPlaylistId` |
| `get_playlist(playlist_id)` | `browse` con `"VL" + id` | paginación hasta el final |
| `get_watch_playlist(video_id, playlist_id?, radio)` | `next` | "a continuación", radio (`playlistId: "RDAMVM" + videoId`), pestaña de letras (`browseId` de letras) y relacionados |
| `get_lyrics(browse_id)` | `browse` | letras sin sincronizar (y sincronizadas cuando las devuelva) |
| `get_charts(country)` | `browse` con `FEmusic_charts` | |
| `get_mood_categories()` / `get_mood_playlists(params)` | `browse` con `FEmusic_moods_and_genres` | |
| `get_new_releases()` | `browse` con `FEmusic_new_releases` | |
| Con sesión: `get_library_*`, `get_liked_songs` (`VLLM`), `rate_song`, `create_playlist`, `add_playlist_items`, `remove_playlist_items`, `edit_playlist` | varios (`browse`, `like/like`, `playlist/create`, `browse/edit_playlist`) | seguir ytmusicapi |

Los `browseId` y `params` exactos se verifican contra ytmusicapi al implementar.

## Parsing defensivo
YouTube cambia la forma del JSON con frecuencia. Reglas:
- Helper de navegación: `nav(&json, &["contents", "singleColumnBrowseResultsRenderer", "tabs", 0, ...]) -> Option<&Value>` con segmentos de clave o índice.
- Cada parser devuelve `Option<T>` por elemento y el resultado global filtra los `None`, registrando en el log cuántos elementos no se pudieron parsear. Una estantería rota no rompe la página.
- Los "runs" de texto (`{"runs":[{"text":...,"navigationEndpoint":...}]}`) se parsean con un helper que separa artistas, álbum, año y duración según los `navigationEndpoint` (canal de artista, browseId de álbum) y no según la posición.
- Duraciones "3:45" / "1:02:03" → milisegundos.
- Miniaturas: elegir la de mayor resolución y guardar la URL base; el tamaño se pide después con sufijo `=wN-hN` para `lh3.googleusercontent.com` / `yt3.ggpht.com`, o el nombre de archivo adecuado para `i.ytimg.com`.

## Modelos de dominio (en `crates/common`)

```rust
pub struct Track { pub video_id: String, pub title: String, pub artists: Vec<ArtistRef>, pub album: Option<AlbumRef>, pub duration_ms: Option<u64>, pub thumbnail: Option<Thumb>, pub explicit: bool, pub kind: TrackKind /* Song (ATV) | Video (OMV/UGC) */, pub year: Option<u16> }
pub struct ArtistRef { pub id: Option<String>, pub name: String }
pub struct AlbumRef { pub id: Option<String>, pub title: String }
pub struct Album { ... pistas, año, tipo (álbum/EP/sencillo), artistas, carátula, playlist_id }
pub struct Artist { ... nombre, descripción, suscriptores, top_tracks, albums, singles, videos, related }
pub struct Playlist { ... id, título, autor, descripción, pistas, total }
pub struct Shelf { pub title: String, pub items: Vec<ShelfItem> }
```

`TrackKind` viene de `musicVideoType` (`MUSIC_VIDEO_TYPE_ATV` = canción de audio oficial, `OMV` = videoclip oficial, `UGC` = subido por usuario). Se usa para preferir versiones de audio (F2).

## Preferir la versión "canción" (F2)
Si una pista es `OMV`/`UGC` y el ajuste "preferir versiones de audio" está activo: buscar `"{artista} {título}"` con filtro songs y, si hay una coincidencia con puntuación ≥ 0,9 (algoritmo de `sync.md`), reproducir esa en su lugar. El mapeo se guarda en caché.

## Estado observado (2026-09, T1.1)
- **Búsqueda sin filtro:** tras la tarjeta `musicCardShelfRenderer` (resultado destacado) ya no vienen estanterías por categoría, sino muchos `itemSectionRenderer` con un solo `musicResponsiveListItemRenderer` cada uno. Los subtítulos empiezan por una etiqueta de tipo traducida ("Canción", "Álbum").
- **Tipo de cada elemento:** se decide por `pageType` del `browseEndpoint` (`MUSIC_PAGE_TYPE_ALBUM`/`ARTIST`/`PLAYLIST`/`USER_CHANNEL`), el prefijo del `browseId` (`MPRE`, `UC`, `VL`) y `musicVideoType`, nunca por textos traducidos. Los álbumes se clasifican en álbum/EP/sencillo por su etiqueta (lista de traducciones conocidas; si no se reconoce, `kind = null`).
- **Resultado destacado de tipo perfil** (`MUSIC_PAGE_TYPE_USER_CHANNEL`): no se soporta; se promociona el primer elemento de la tarjeta. Las canciones dentro de la tarjeta de un artista no traen artista en su subtítulo: heredan el de la tarjeta.
- **Continuación de búsqueda filtrada:** sigue siendo `continuationContents.musicShelfContinuation` pidiendo `&ctoken=…&continuation=…&type=next`; el parser acepta también el formato nuevo `onResponseReceivedCommands[].appendContinuationItemsAction`.
- `visitorData` llega en `responseContext` de la primera respuesta; se reutiliza como `X-Goog-Visitor-Id` (no hace falta descargar la página HTML).
- Sugerencias: la primera sección trae consultas y la segunda elementos directos (artistas, canciones), que se devuelven aparte.

## Caché
Respuestas parseadas guardadas en la tabla `api_cache` (clave = endpoint + parámetros normalizados, p. ej. `search:<hl>:<gl>:<filtro>:<consulta normalizada>`), como JSON sin comprimir por ahora. El contrato es el trait `KvCache` de `sonora-common`; la entrada caducada se sirve y se refresca detrás (una sola actualización en vuelo por clave) y se purga 7 días después de caducar. Las páginas de continuación no se cachean. TTL: búsqueda 10 min, artista/álbum 24 h, inicio 30 min, listas 6 h. Stale-while-revalidate: devolver la caché y refrescar detrás si caducó.

## Pruebas
- `tests/fixtures/ytm/*.json`: respuestas reales grabadas con `scripts/record-fixtures` (búsqueda de cada filtro, artista, álbum, playlist larga con continuación, inicio, next/radio, letras).
- Cada parser tiene tests sobre fixtures. Un test de humo opcional (`#[ignore]`) contra la red real.
