# Spec: plataforma base, espejo con Spotify y compartir doble (F3)

Pedido del usuario (2026-09-28): elegir una plataforma "base" (en su caso Spotify). Toda la biblioteca de la base se trae a Sonora y cada cambio hecho en Sonora se refleja en la base, y al revés. La reproducción sigue siendo desde YouTube Music. Condición: **gratis y sin Premium**. La API oficial de Spotify no sirve como única vía, porque desde febrero de 2026 una app en modo desarrollo exige que su dueño tenga Premium.

## Ajuste
- `sync.base`: `sonora` (por defecto; sin espejo) | `spotify` | `ytm`.
- Al elegir una base: importación completa inicial y activación del espejo. Al cambiarla: el espejo anterior se detiene y los vínculos se conservan.

## Puente de sesión web de Spotify (sin Premium, sin app de desarrollador)
Es el mismo enfoque que ya usamos con YouTube Music: la sesión real del usuario.
- **Inicio de sesión:** ventana de WebView en `open.spotify.com`. El usuario entra con su cuenta, gratuita o Premium, y la sesión queda en un perfil de WebView propio de Sonora. Las cookies nunca se copian a la base de datos. Si hiciera falta guardar algo, iría al llavero (`secrets.rs`).
- **Ventana oculta de servicio:** una segunda WebView oculta con el reproductor web cargado, en silencio y sin reproducir nada. Sonora le inyecta un script pequeño (la "extensión"). Ese script:
  - toma el token que el propio reproductor web obtiene (con su TOTP y su client-token), sin reimplementar esos mecanismos, que Spotify cambia a menudo;
  - ejecuta las operaciones con las mismas APIs internas que usa el reproductor web: pathfinder GraphQL en `api-partner.spotify.com` para biblioteca y búsqueda, y el servicio de playlists (spclient) para crear, renombrar, cambiar la portada, añadir, quitar y mover canciones;
  - lee los identificadores de las consultas persistidas (hashes) de las peticiones del propio reproductor o de su JavaScript, nunca fijados a mano, y avisa si faltan.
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
