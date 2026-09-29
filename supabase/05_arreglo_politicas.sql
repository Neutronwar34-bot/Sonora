-- Sonora en la nube — arreglo (2026-09-29): crear playlists y Jams fallaba
-- con «new row violates row-level security policy». Al insertar, Postgres
-- comprueba que puedes LEER la fila nueva, y la regla de lectura la buscaba
-- en la tabla antes de que existiera. Ahora el dueño la puede leer
-- directamente. No crea tablas: ejecutar tal cual («Run»).

drop policy if exists "playlists leer" on public.playlists;
create policy "playlists leer" on public.playlists
  for select to authenticated
  using (owner_id = auth.uid() or public.can_read_playlist(id));

drop policy if exists "jam leer" on public.jam_sessions;
create policy "jam leer" on public.jam_sessions
  for select to authenticated
  using (host_id = auth.uid() or public.in_jam(id) or public.is_friend(host_id, auth.uid()));
