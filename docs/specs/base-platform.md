# Spec: plataforma base, espejo con Spotify y compartir doble (F3)

Pedido del usuario (2026-09-28): elegir una plataforma "base" (en su caso Spotify). Toda la biblioteca de la base se trae a Sonora y cada cambio hecho en Sonora se refleja en la base, y al revés. La reproducción sigue siendo desde YouTube Music. Condición: **gratis y sin Premium**. La API oficial de Spotify no sirve como única vía, porque desde febrero de 2026 una app en modo desarrollo exige que su dueño tenga Premium.

## Fuentes de la biblioteca (2026-09-29, sustituye a la "plataforma base")
Pedido del usuario: un modo con todo (Sonora + YouTube Music + Spotify), otro solo con YouTube Music y otro solo con Spotify, sin mezclar las bibliotecas para no perder información, y con la opción de "subir" cosas de una a otra.
- Ajuste `library.source`: `all` (por defecto) | `ytm` | `spotify`. Se elige en Biblioteca, en Me gusta y en Ajustes. El antiguo `accounts.base_platform` se conserva solo para leer ajustes viejos.
- Tabla `library_origins (kind, id, origin)`: cada me gusta, álbum guardado o artista seguido lleva sus orígenes (`sonora`, `ytm`, `spotify`; puede tener varios) y existe mientras le quede alguno. En las playlists, el origen sale de sus vínculos (`remote_ytm_id`, `remote_spotify_id`) más las filas `playlist`, que marcan a qué plataforma se debe subir.
- Las vistas filtran por la fuente: me gusta, álbumes, artistas y playlists.
- Lo que el usuario marca o crea va a la fuente activa. En `all` va a Sonora y a cada plataforma conectada. Quitar un me gusta en `all` lo quita de todas partes; en una fuente concreta solo quita ese origen.
- El espejo con Spotify funciona siempre que Spotify esté conectado, y solo con lo que tiene origen `spotify`. Lo de YouTube Music no pasa a Spotify salvo que el usuario lo suba:
  - playlists: menú "Subir a Spotify / YouTube Music"; Spotify queda sincronizada por el espejo y YouTube Music recibe una exportación que deja la playlist vinculada;
  - me gusta: en Ajustes, "Copiar mis me gusta de X a Y".
- La sincronización de YouTube Music marca con origen `ytm` los me gusta que trae.
- Al migrar, lo que ya había queda con origen `sonora` y el estado del espejo se reinicia vacío; con una base vacía, la primera pasada no borra nada en ningún lado.

## Puente de sesión web de Spotify (sin Premium, sin app de desarrollador)
Es el mismo enfoque que ya usamos con YouTube Music: la sesión real del usuario.
- **Inicio de sesión:** ventana de WebView en `open.spotify.com`. El usuario entra con su cuenta, gratuita o Premium, y la sesión queda en un perfil de WebView propio de Sonora. Las cookies nunca se copian a la base de datos. Si hiciera falta guardar algo, iría al llavero (`secrets.rs`).
- **Ventana oculta de servicio:** una segunda WebView oculta con el reproductor web cargado, en silencio y sin reproducir nada. Sonora le inyecta un script pequeño (la "extensión"). Ese script:
  - toma el token que el propio reproductor web obtiene (con su TOTP y su client-token), sin reimplementar esos mecanismos, que Spotify cambia a menudo;
  - también toma el `client-token` de las peticiones del propio reproductor;
  - Sonora hace las operaciones desde Rust (`crates/sync/src/pathfinder.rs`) con las mismas APIs internas del reproductor web: pathfinder GraphQL en `api-partner.spotify.com` para la biblioteca y la búsqueda, y el servicio de playlists (spclient) para crear, renombrar y cambiar la portada. La API pública (`api.spotify.com`) responde 429 a los tokens del reproductor web;
  - los hashes de las consultas persistidas se sacan del JavaScript del reproductor (`web-player.*.js` y `xpui-routes-search.*.js`). Si Spotify los cambia, la respuesta es "PersistedQueryNotFound" y hay que actualizarlos.
- **Comunicación:** comandos de Tauri ↔ eventos de la ventana oculta. Una operación a la vez, con pausas entre llamadas (ritmo humano) y reintentos con espera ante 429.
- **Si el puente falla** porque Spotify cambió algo, se usa la API oficial cuando el usuario tenga una app con Premium (T3.3). Si no, el espejo queda en pausa con un aviso claro y los cambios pendientes se guardan en la cola de salida.
- **Riesgo aceptado por el usuario:** usa APIs internas no documentadas (zona gris de los términos de Spotify). Es para uso personal y no comercial, igual que la integración con YouTube Music.

## Importación completa (base → Sonora)
- Me gusta (todas), playlists propias y seguidas (sin límite de 100), álbumes guardados y artistas seguidos.
- Cada canción de Spotify se empareja con YouTube Music usando el emparejador de T3.1. Las dudosas van a la revisión de T3.5, y las decisiones se guardan y se reutilizan.
- Los vínculos se guardan como hoy: `remote_spotify_id` en las playlists y la tabla de coincidencias para canciones, álbumes y artistas.

## Espejo Sonora → base (cola de salida)
- Tabla `mirror_outbox` (operación, objeto, datos, intentos, error y fecha). Cada cambio local la alimenta en la misma transacción que el cambio, así que no se pierde nada al cerrar la app.
- Operaciones: dar o quitar me gusta; crear, renombrar o borrar una playlist; cambiar la descripción o la portada; añadir, quitar o mover canciones; guardar o quitar álbumes; seguir o dejar de seguir artistas.
- Las canciones sin equivalente en Spotify no se envían y quedan marcadas en la interfaz. Los archivos locales tampoco se envían.

## Espejo base → Sonora
- Sondeo cada 5 minutos con la app abierta y al abrirla. Por cada playlist se compara su `revision`/`snapshot`, y así solo se descarga lo que cambió.
- **Conflictos:** gana el cambio más reciente. Un borrado remoto de una playlist solo se aplica tras confirmarlo en la interfaz, nunca en silencio.

## YouTube Music como base
- Se usan los mismos mecanismos con el proveedor de T3.2 (sesión de YTM, lectura y escritura). No hace falta emparejar, porque los ids de vídeo son los mismos.

## Compartir doble
- "Compartir" ofrece:
  - el enlace de YouTube Music;
  - el de Spotify, que sale del vínculo si existe o, si no, de la API pública de Odesli/song.link (`api.song.link/v1-alpha.1/links`, gratis y sin clave, con caché);
  - un enlace universal `song.link` que abre una página con botones para todas las plataformas.
- Funciona sin cuenta de Spotify.
