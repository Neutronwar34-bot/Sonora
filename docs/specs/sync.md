# Spec: sincronización con YouTube Music y Spotify (`crates/sync`) — F3

## Objetivo
Importar playlists desde YouTube Music y Spotify a Sonora, y exportar playlists de Sonora a ambas plataformas, con un emparejado de canciones fiable y revisión manual de los casos dudosos.

## Proveedores

```rust
#[async_trait]
pub trait MusicProvider {
    fn id(&self) -> ProviderId;                       // YtmInternal | YoutubeDataApi | Spotify
    async fn list_playlists(&self) -> Result<Vec<RemotePlaylist>>;
    async fn get_playlist_tracks(&self, id: &str) -> Result<Vec<RemoteTrack>>;
    async fn search_tracks(&self, q: &TrackQuery, limit: usize) -> Result<Vec<RemoteTrack>>;
    async fn create_playlist(&self, name: &str, desc: &str, public: bool) -> Result<String>;
    async fn add_tracks(&self, playlist_id: &str, ids: &[String]) -> Result<()>;
    fn quota(&self) -> Option<QuotaStatus>;
}
```

### YouTube Music interno (`YtmInternal`)
- Usa `crates/ytm` con la sesión del usuario (cookies en el llavero).
- Sin cuota formal. Ritmo máximo: 1 petición de escritura por segundo, lotes de hasta 50 pistas por `add_playlist_items`.
- La búsqueda de candidatos usa el filtro songs (y videos como segunda opción).

### YouTube Data API v3 (`YoutubeDataApi`)
- OAuth 2.0 para aplicaciones de escritorio con PKCE y redirección de loopback `http://127.0.0.1:<puerto>/`. Client ID y secret los pone el usuario en ajustes. Alcance `https://www.googleapis.com/auth/youtube`.
- Coste de cuota: `playlists.insert` 50 unidades, `playlistItems.insert` 50 unidades por pista, `playlists.list`/`playlistItems.list` 1 unidad por página. Cuota diaria por defecto: 10 000 unidades (≈ 195 pistas al día).
- La búsqueda de candidatos **no** usa `search.list` (100 unidades por llamada): usa Innertube anónimo y solo se usa la API oficial para escribir.
- `QuotaStatus` estimado localmente y reiniciado a medianoche hora del Pacífico (que es cuando Google reinicia la cuota). Si se agota, el trabajo queda en pausa y se reanuda solo al día siguiente.

### Spotify (`Spotify`)
- OAuth Authorization Code con PKCE; Client ID del usuario; redirección `http://127.0.0.1:43210/callback` (Spotify no acepta `localhost`, sí la IP de loopback).
- Alcances: `playlist-read-private`, `playlist-read-collaborative`, `playlist-modify-private`, `playlist-modify-public`, `user-library-read`.
- Endpoints: búsqueda (`/v1/search?type=track`, admite `isrc:XXXX` y los filtros `track:` y `artist:`), playlists del usuario, pistas de una playlist (paginadas de 100 en 100), crear playlist, añadir pistas (máximo 100 URIs por petición).
- Spotify ha ido cerrando partes de su API para apps nuevas (recomendaciones, características de audio). No depender de nada más que lo listado. **Verificar en la documentación vigente de Spotify los paths exactos antes de implementar**, porque han cambiado.
- Respetar `429` con la cabecera `Retry-After`.
- Tokens (acceso y refresco) en el llavero; refresco automático.

## Emparejado de canciones

### Normalización
Para título y artistas:
1. Minúsculas, NFKD, quitar diacríticos.
2. Quitar sufijos entre paréntesis o corchetes y tras guiones cuando contienen: official (music) video, official audio, lyric(s) video, lyrics, audio, visualizer, hd, hq, 4k, remaster(ed) (año), mv, video oficial, letra.
3. Extraer y apartar "feat./ft./featuring/con/with X" como artistas secundarios.
4. Conservar y marcar variantes que cambian la canción: live/en vivo, acoustic/acústico, remix, instrumental, sped up, slowed, cover, karaoke, versión.
5. Colapsar espacios y puntuación.

### Candidatos
1. Si hay ISRC y el destino es Spotify: búsqueda `isrc:XXXX`. Si da resultado → coincidencia exacta (puntuación 1,0).
2. Si no: búsqueda `"{artista principal} {título normalizado}"`, 5–10 resultados.

### Puntuación (0–1)
```
score = 0.45 * sim(título)
      + 0.30 * sim(artistas)       // mejor emparejado entre conjuntos de artistas
      + 0.15 * dur_score           // 1 si |Δ| ≤ 2 s; lineal hasta 0 en |Δ| = 10 s
      + 0.10 * sim(álbum)          // si ambos lo tienen; si no, se redistribuye el peso
penalizaciones:
  - variante distinta (live vs estudio, remix vs original...): −0.35
  - kind = video (UGC) cuando hay un candidato song con score similar: −0.05
```
`sim` = Jaro-Winkler de `strsim` sobre los textos normalizados, con bonus si uno contiene al otro completo.

### Decisión
- ≥ 0,90: automática.
- 0,70–0,90: a revisión (se muestran los 3 mejores candidatos con portada, duración y botón de escuchar 10 s).
- < 0,70: "no encontrada", con búsqueda manual en la pantalla de revisión.
- Las decisiones del usuario se guardan (`sync_matches`) y se reutilizan en futuras sincronizaciones.

## Trabajos
- Tablas `sync_jobs` (dirección, proveedor, playlist origen y destino, estado, contadores) y `sync_job_items` (pista, estado, candidato elegido, puntuación) en una migración de F3.
- Fases del trabajo: leer origen → emparejar (en paralelo, máx. 4) → revisión (si hay dudosas y el usuario no eligió "solo automáticas") → crear playlist destino → añadir por lotes → guardar el vínculo (`remote_*_id`).
- Reanudable tras cerrar la app o agotar cuota.
- Resincronizar una playlist ya vinculada: solo añade al destino lo nuevo (y opcionalmente quita lo eliminado, con confirmación).

## Interfaz
Vista "Sincronizar": cuentas conectadas, lista de playlists de cada lado, dirección, progreso en vivo, pantalla de revisión, historial de trabajos e informe final (encontradas, revisadas, no encontradas; exportable a CSV).
