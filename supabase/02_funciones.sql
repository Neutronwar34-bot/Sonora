-- Sonora en la nube (Supabase) — 2 de 4: funciones y disparadores.
-- No crea tablas: el editor no pregunta por RLS. Ejecutar tal cual.

-- Perfil automático al registrarse (nombre = lo que la app mande, o el correo).
create or replace function public.handle_new_user()
returns trigger
language plpgsql
security definer set search_path = public
as $$
begin
  insert into public.profiles (id, display_name)
  values (
    new.id,
    coalesce(nullif(new.raw_user_meta_data ->> 'display_name', ''), split_part(new.email, '@', 1))
  )
  on conflict (id) do nothing;
  return new;
end;
$$;

drop trigger if exists on_auth_user_created on auth.users;
create trigger on_auth_user_created
  after insert on auth.users
  for each row execute function public.handle_new_user();

-- ¿Son amigos (amistad aceptada en cualquier sentido)?
create or replace function public.is_friend(a uuid, b uuid)
returns boolean
language sql stable
security definer set search_path = public
as $$
  select exists (
    select 1 from public.friendships f
    where f.status = 'accepted'
      and ((f.user_id = a and f.friend_id = b) or (f.user_id = b and f.friend_id = a))
  );
$$;

-- ¿Puede la cuenta actual ver o editar esta playlist?
create or replace function public.can_read_playlist(pid uuid)
returns boolean
language sql stable
security definer set search_path = public
as $$
  select exists (
    select 1 from public.playlists p
    where p.id = pid
      and (
        p.owner_id = auth.uid()
        or exists (select 1 from public.playlist_members m where m.playlist_id = pid and m.user_id = auth.uid())
        or (p.shared and public.is_friend(p.owner_id, auth.uid()))
      )
  );
$$;

create or replace function public.can_edit_playlist(pid uuid)
returns boolean
language sql stable
security definer set search_path = public
as $$
  select exists (
    select 1 from public.playlists p
    where p.id = pid
      and (
        p.owner_id = auth.uid()
        or exists (
          select 1 from public.playlist_members m
          where m.playlist_id = pid and m.user_id = auth.uid() and m.role = 'editor'
        )
      )
  );
$$;

-- ¿Está la cuenta actual en esta Jam (anfitrión o invitado)?
create or replace function public.in_jam(jid uuid)
returns boolean
language sql stable
security definer set search_path = public
as $$
  select exists (select 1 from public.jam_sessions j where j.id = jid and j.host_id = auth.uid())
      or exists (select 1 from public.jam_members m where m.jam_id = jid and m.user_id = auth.uid());
$$;

-- Aceptar una solicitud de amistad por código (la crea en ambos sentidos).
create or replace function public.add_friend_by_code(code text)
returns uuid
language plpgsql
security definer set search_path = public
as $$
declare
  other uuid;
begin
  select id into other from public.profiles where friend_code = upper(trim(code));
  if other is null or other = auth.uid() then
    raise exception 'código no válido';
  end if;
  -- Si la otra persona ya lo pidió, queda aceptada; si no, pendiente.
  if exists (select 1 from public.friendships where user_id = other and friend_id = auth.uid()) then
    update public.friendships set status = 'accepted' where user_id = other and friend_id = auth.uid();
    insert into public.friendships (user_id, friend_id, status) values (auth.uid(), other, 'accepted')
      on conflict (user_id, friend_id) do update set status = 'accepted';
  else
    insert into public.friendships (user_id, friend_id) values (auth.uid(), other)
      on conflict do nothing;
  end if;
  return other;
end;
$$;

-- `updated_at` al día en cada cambio.
create or replace function public.touch_updated_at()
returns trigger
language plpgsql
as $$
begin
  new.updated_at = now();
  return new;
end;
$$;

do $$
declare t text;
begin
  foreach t in array array['library_items', 'playlists', 'user_settings', 'jam_sessions'] loop
    execute format('drop trigger if exists touch_%1$s on public.%1$s', t);
    execute format('create trigger touch_%1$s before update on public.%1$s
                    for each row execute function public.touch_updated_at()', t);
  end loop;
end;
$$;
