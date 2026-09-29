-- Sonora en la nube (Supabase) — 4 de 4: tiempo real.
-- Avisa al instante a los otros dispositivos (y a tus amigos) de los cambios
-- en playlists compartidas, amistades y sesiones Jam. RLS sigue aplicándose:
-- cada quien solo recibe las filas que puede leer. Ejecutar tal cual.

do $$
declare t text;
begin
  foreach t in array array['profiles', 'playlists', 'playlist_items', 'playlist_members', 'friendships',
                           'jam_sessions', 'jam_members', 'library_items'] loop
    if not exists (
      select 1 from pg_publication_tables
      where pubname = 'supabase_realtime' and schemaname = 'public' and tablename = t
    ) then
      execute format('alter publication supabase_realtime add table public.%I', t);
    end if;
  end loop;
end;
$$;
