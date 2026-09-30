# Spec: cuentas y nube (Supabase)

## Principios
- Opcional: sin cuenta, Sonora funciona igual que antes (todo local).
- La app solo conoce la **URL del proyecto** y la **clave publishable**. Ambas son públicas por diseño; la seguridad la dan las políticas RLS de `supabase/03_politicas_rls.sql`. La clave secreta y la *service_role* nunca se usan.
- Los tokens de sesión (access y refresh) van al llavero del sistema (`secrets.rs`), nunca a SQLite ni a los ajustes.
- Todo el tráfico lo hace Rust (`crates/cloud`, reqwest): así la sincronización funciona sin la interfaz abierta y es igual en PC y Android. La Jam y Conectar consultan con sondeos cortos (no hay cliente de Realtime todavía; ver Deuda en PROGRESS).

## Auth (GoTrue)
- `POST {url}/auth/v1/signup` `{email, password, data: {display_name}}`; `POST {url}/auth/v1/token?grant_type=password`; `POST {url}/auth/v1/token?grant_type=refresh_token`; `POST {url}/auth/v1/logout`.
- Cabeceras: `apikey: <publishable>` y `Authorization: Bearer <access_token>` (o la clave si no hay sesión).
- Si el proyecto exige confirmar el correo, el registro lo indica y la app lo explica.
- El token se renueva cuando le queda menos de 1 minuto y ante un 401.

## Datos (PostgREST, `{url}/rest/v1/<tabla>`)
- Me gusta, álbumes y artistas → `library_items` (`kind`, `item_id` = id de YouTube Music, `data` = JSON del modelo, `deleted`).
- Playlists propias → `playlists` + `playlist_items` (posición en coma flotante; la pista como JSON). Una playlist local se vincula con su id de la nube (columna local `cloud_id`).
- Escuchas → `plays` (subida incremental desde la última enviada; nunca se borran por sincronizar).
- Ajustes transferibles → `user_settings.data` (apariencia, ecualizador, reproducción; nunca rutas ni dispositivos).
- Fusión a tres bandas igual que el espejo (`sonora_sync::mirror`), con estado en `mirror_state` (clases `cloud_*`).

## Amigos y compartir
- `rpc/add_friend_by_code` crea la amistad (aceptada si el otro ya lo había pedido).
- «Escuchando ahora»: `profiles.now_playing` (`{track, at}`), publicado al cambiar de canción (y vaciado al pausar un rato); los amigos lo leen al abrir la vista y cada 30 s mientras está abierta.
- Playlist compartida: `playlists.shared = true` y/o filas en `playlist_members`; aparece en «Compartidas contigo» de la otra persona.

## Blend
- Escuchas de los últimos 90 días de ambos: tops intercalados (una y una), artistas en común primero, sin repetir; 50 canciones; playlist del sistema `blend:<amigo>`, regenerada a diario.

## Jam
- Tabla `jam_sessions.state` = `{track, position_ms, playing, updated_at, queue}`. El anfitrión la actualiza al cambiar de canción, pausar o saltar; los invitados reciben el cambio por Realtime (`postgres_changes`) y ajustan su reproductor (tolerancia de 2 s).
- Cualquiera en la Jam puede añadir a la cola compartida.

## Conectar (T5.0, `supabase/06_conectar.sql`)
- Cada instalación tiene un id de dispositivo estable (UUID en los ajustes locales, sección `connect`) y un nombre (por defecto el del equipo o «Celular»).
- `rpc/connect_sync {dev, dev_name, dev_kind, dev_state}` en cada ciclo: publica el estado (`{track, position_ms, playing, volume, at}`; `null` = sin cambios), devuelve y borra las órdenes pendientes para este dispositivo y lista los otros dispositivos vistos en los últimos 90 s.
- Ritmo: 1,5 s si otro dispositivo está activo y controlando (orden en los últimos 2 min), 3 s si hay otro dispositivo encendido, 20 s si no. En el celular solo corre con la app visible o reproduciendo.
- Órdenes (`device_commands.command`): `{type: "play" | "pause" | "next" | "prev" | "seek" | "volume" | "play_track" | "transfer_out"}` con `position_ms`, `volume`, `track`, `queue`, `index` según el tipo. Las de más de 30 s se ignoran.
- Transferir («Reproducir aquí»): este dispositivo lee el estado del otro, carga pista, cola y posición, y le envía `transfer_out` (pausar allí).
- Al salir: `rpc/connect_leave`.
