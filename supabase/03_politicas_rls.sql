-- Sonora en la nube (Supabase) — 3 de 4: políticas de seguridad (RLS).
-- Definen quién puede leer y escribir cada fila. No crea tablas: el editor
-- no pregunta por RLS. Ejecutar tal cual, DESPUÉS de los scripts 1 y 2.

-- profiles: cualquiera con sesión ve nombres (para agregar amigos por código);
-- cada quien edita solo el suyo.
drop policy if exists "profiles leer" on public.profiles;
create policy "profiles leer" on public.profiles
  for select to authenticated using (true);
drop policy if exists "profiles editar el mío" on public.profiles;
create policy "profiles editar el mío" on public.profiles
  for update to authenticated using (id = auth.uid()) with check (id = auth.uid());

-- friendships: las ves si estás en ellas; las creas desde tu lado; la otra
-- persona acepta; cualquiera de los dos la borra.
drop policy if exists "amistades leer" on public.friendships;
create policy "amistades leer" on public.friendships
  for select to authenticated using (auth.uid() in (user_id, friend_id));
drop policy if exists "amistades pedir" on public.friendships;
create policy "amistades pedir" on public.friendships
  for insert to authenticated with check (user_id = auth.uid() and status = 'pending');
drop policy if exists "amistades aceptar" on public.friendships;
create policy "amistades aceptar" on public.friendships
  for update to authenticated using (friend_id = auth.uid()) with check (friend_id = auth.uid());
drop policy if exists "amistades borrar" on public.friendships;
create policy "amistades borrar" on public.friendships
  for delete to authenticated using (auth.uid() in (user_id, friend_id));

-- library_items y user_settings: solo lo tuyo.
drop policy if exists "biblioteca propia" on public.library_items;
create policy "biblioteca propia" on public.library_items
  for all to authenticated using (user_id = auth.uid()) with check (user_id = auth.uid());
drop policy if exists "ajustes propios" on public.user_settings;
create policy "ajustes propios" on public.user_settings
  for all to authenticated using (user_id = auth.uid()) with check (user_id = auth.uid());

-- plays: escribes las tuyas; lees las tuyas y las de tus amigos (Blend).
drop policy if exists "escuchas leer" on public.plays;
create policy "escuchas leer" on public.plays
  for select to authenticated using (user_id = auth.uid() or public.is_friend(user_id, auth.uid()));
drop policy if exists "escuchas escribir" on public.plays;
create policy "escuchas escribir" on public.plays
  for insert to authenticated with check (user_id = auth.uid());
drop policy if exists "escuchas borrar" on public.plays;
create policy "escuchas borrar" on public.plays
  for delete to authenticated using (user_id = auth.uid());

-- playlists: las ves si eres dueño, miembro o amigo (si está compartida);
-- las editan el dueño y los miembros «editor»; solo el dueño la borra.
drop policy if exists "playlists leer" on public.playlists;
create policy "playlists leer" on public.playlists
  for select to authenticated using (owner_id = auth.uid() or public.can_read_playlist(id));
drop policy if exists "playlists crear" on public.playlists;
create policy "playlists crear" on public.playlists
  for insert to authenticated with check (owner_id = auth.uid());
drop policy if exists "playlists editar" on public.playlists;
create policy "playlists editar" on public.playlists
  for update to authenticated using (public.can_edit_playlist(id)) with check (public.can_edit_playlist(id));
drop policy if exists "playlists borrar" on public.playlists;
create policy "playlists borrar" on public.playlists
  for delete to authenticated using (owner_id = auth.uid());

-- playlist_members: los ve quien puede ver la playlist; solo el dueño invita
-- o quita (y cada quien puede salirse).
drop policy if exists "miembros leer" on public.playlist_members;
create policy "miembros leer" on public.playlist_members
  for select to authenticated using (public.can_read_playlist(playlist_id));
drop policy if exists "miembros invitar" on public.playlist_members;
create policy "miembros invitar" on public.playlist_members
  for insert to authenticated with check (
    exists (select 1 from public.playlists p where p.id = playlist_id and p.owner_id = auth.uid())
    and public.is_friend(user_id, auth.uid())
  );
drop policy if exists "miembros quitar" on public.playlist_members;
create policy "miembros quitar" on public.playlist_members
  for delete to authenticated using (
    user_id = auth.uid()
    or exists (select 1 from public.playlists p where p.id = playlist_id and p.owner_id = auth.uid())
  );

-- playlist_items: se leen si puedes ver la playlist y se cambian si puedes editarla.
drop policy if exists "canciones leer" on public.playlist_items;
create policy "canciones leer" on public.playlist_items
  for select to authenticated using (public.can_read_playlist(playlist_id));
drop policy if exists "canciones añadir" on public.playlist_items;
create policy "canciones añadir" on public.playlist_items
  for insert to authenticated with check (public.can_edit_playlist(playlist_id));
drop policy if exists "canciones mover" on public.playlist_items;
create policy "canciones mover" on public.playlist_items
  for update to authenticated using (public.can_edit_playlist(playlist_id)) with check (public.can_edit_playlist(playlist_id));
drop policy if exists "canciones quitar" on public.playlist_items;
create policy "canciones quitar" on public.playlist_items
  for delete to authenticated using (public.can_edit_playlist(playlist_id));

-- jam_sessions: la creas tú; la ven y controlan quienes están dentro (y los
-- amigos del anfitrión, para poder unirse); solo el anfitrión la borra.
drop policy if exists "jam leer" on public.jam_sessions;
create policy "jam leer" on public.jam_sessions
  for select to authenticated using (host_id = auth.uid() or public.in_jam(id) or public.is_friend(host_id, auth.uid()));
drop policy if exists "jam crear" on public.jam_sessions;
create policy "jam crear" on public.jam_sessions
  for insert to authenticated with check (host_id = auth.uid());
drop policy if exists "jam controlar" on public.jam_sessions;
create policy "jam controlar" on public.jam_sessions
  for update to authenticated using (public.in_jam(id)) with check (public.in_jam(id));
drop policy if exists "jam terminar" on public.jam_sessions;
create policy "jam terminar" on public.jam_sessions
  for delete to authenticated using (host_id = auth.uid());

-- jam_members: te unes tú mismo si eres amigo del anfitrión; te sales tú.
drop policy if exists "jam miembros leer" on public.jam_members;
create policy "jam miembros leer" on public.jam_members
  for select to authenticated using (public.in_jam(jam_id));
drop policy if exists "jam unirse" on public.jam_members;
create policy "jam unirse" on public.jam_members
  for insert to authenticated with check (
    user_id = auth.uid()
    and exists (select 1 from public.jam_sessions j where j.id = jam_id and not j.ended
                and (j.host_id = auth.uid() or public.is_friend(j.host_id, auth.uid())))
  );
drop policy if exists "jam salir" on public.jam_members;
create policy "jam salir" on public.jam_members
  for delete to authenticated using (user_id = auth.uid());
