# Base de datos en la nube (Supabase)

Se hace una sola vez, en tu proyecto de Supabase → **SQL Editor** → «New query». Pega cada archivo entero y pulsa **Run**, **en este orden**:

| Orden | Archivo | ¿Crea tablas? | Qué elegir si el editor pregunta por RLS |
|---|---|---|---|
| 1 | `01_tablas.sql` | Sí | **«Run and enable RLS»**. El script ya activa RLS en todas sus tablas, así que las dos opciones dan lo mismo, pero elige esa. |
| 2 | `02_funciones.sql` | No (funciones y disparadores) | No debería preguntar. Si lo hace, «Run». |
| 3 | `03_politicas_rls.sql` | No (reglas de seguridad) | No debería preguntar. Si lo hace, «Run». |
| 4 | `04_tiempo_real.sql` | No (activa avisos en tiempo real) | No debería preguntar. Si lo hace, «Run». |
| 5 | `05_arreglo_politicas.sql` | No (corrige dos reglas) | «Run». Solo si ya habías ejecutado el 3 antes del 29-09-2026 (el 3 actual ya lo incluye). |
| 6 | `06_conectar.sql` | Sí (`devices`, `device_commands`) | **«Run and enable RLS»** (el script ya activa RLS y crea sus reglas). Hace falta para «Conectar»: ver y controlar desde el celular lo que suena en el PC y al revés. |
| 7 | `07_origenes.sql` | No (añade una columna) | «Run». Para que el celular separe las playlists por origen (Spotify, YouTube Music, Sonora). Sin él todo sigue funcionando, solo sin esa separación en las playlists. |

**Estado (2026-10-02):** el usuario ya ejecutó 1–4 y, por lo visto en Conectar, el 6. Por si acaso: repetir el **5** no hace daño; falta el **7**.

- **Nunca** elijas «Run without RLS»: dejaría las tablas abiertas a cualquiera que tenga la clave pública.
- Todos los scripts se pueden volver a ejecutar sin romper nada (usan `if not exists` y `drop policy if exists`).

## Claves

- La app usa la **Project URL** y la clave **publishable** (`sb_publishable_…`, o la antigua «anon»). Son públicas por diseño: RLS decide qué puede ver cada cuenta.
- La **secret key** (`sb_secret_…`) y la **service_role** saltan RLS. No van en la app ni en ningún archivo de este proyecto. Si alguna vez se compartieron, se regeneran en *Settings → API Keys* (y *JWT Keys* para las «legacy»).

## Aviso

Los proyectos gratuitos de Supabase se pausan tras una semana sin actividad. Se reactivan desde el panel con un clic, sin perder datos.
