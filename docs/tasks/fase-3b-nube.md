# Fase 3b — Cuentas y nube (Supabase)

Pedido del usuario (2026-09-28): Sonora es un regalo para su novia; quieren cuentas propias, compartir música entre los dos y usar la app en PC y Android con los mismos datos. Se hace después de T3 y antes de Android. Especificación: `specs/cloud.md`. Esquema: `supabase/*.sql` (los ejecuta el usuario una vez).

- **N.1** Cliente de Supabase en Rust (`crates/cloud`): Auth (registro, inicio de sesión con correo y contraseña, renovación del token, cierre), PostgREST (select/upsert/delete con filtros) y RPC. Sesión en el llavero del sistema. Configuración: URL del proyecto y clave publishable (no secretas; en el código con posibilidad de cambiarlas en Ajustes). Ajustes → «Cuenta de Sonora»: crear cuenta, entrar, salir, nombre visible y código de amigo.
- **N.2** Sincronización entre dispositivos: me gusta, álbumes, artistas, playlists propias (con canciones y orden), ajustes transferibles (tema, ecualizador...) y escuchas (para estadísticas conjuntas). Fusión a tres bandas como el espejo (T3.19), cada 5 min y tras cambios.
- **N.3** Amigos: añadir por código, aceptar, quitar; lista con lo que cada uno está escuchando ahora (estado publicado al cambiar de canción).
- **N.4** Playlists compartidas: compartir una playlist con un amigo (editor o solo lectura); sección «Compartidas contigo»; los cambios de cualquiera llegan a los dos.
- **N.5** Blend: playlist generada con los gustos de los dos (tops intercalados y artistas en común) a partir de las escuchas en la nube; se regenera a diario.
- **N.6** Jam: escuchar juntos en tiempo real (Supabase Realtime); el anfitrión manda canción, posición y pausa; los invitados siguen; cada uno reproduce en su equipo. Cola compartida.
