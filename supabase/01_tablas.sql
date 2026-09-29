-- Sonora en la nube (Supabase) — 1 de 4: tablas.
-- Ejecutar en Supabase → SQL Editor. Este script ACTIVA RLS en cada tabla
-- (sin políticas todavía: nadie puede leer ni escribir hasta el script 3).
-- Si el editor pregunta, elegir «Run and enable RLS».

create extension if not exists pgcrypto;

-- Perfil público de cada cuenta (nombre y código para agregar amigos).
create table if not exists public.profiles (
  id           uuid primary key references auth.users (id) on delete cascade,
  display_name text not null default '',
  avatar_url   text,
  friend_code  text not null unique default upper(substr(encode(gen_random_bytes(6), 'hex'), 1, 8)),
  -- «Escuchando ahora» que ven los amigos: {track, at}.
  now_playing  jsonb,
  created_at   timestamptz not null default now()
);
alter table public.profiles add column if not exists now_playing jsonb;

-- Amistades: una fila por petición; 'accepted' cuando la otra persona acepta.
create table if not exists public.friendships (
  user_id    uuid not null references public.profiles (id) on delete cascade,
  friend_id  uuid not null references public.profiles (id) on delete cascade,
  status     text not null default 'pending' check (status in ('pending', 'accepted')),
  created_at timestamptz not null default now(),
  primary key (user_id, friend_id),
  check (user_id <> friend_id)
);

-- Biblioteca de cada cuenta: me gusta, álbumes guardados, artistas seguidos.
-- `deleted` en vez de borrar, para que los otros dispositivos se enteren.
create table if not exists public.library_items (
  user_id    uuid not null references auth.users (id) on delete cascade,
  kind       text not null check (kind in ('like', 'album', 'artist')),
  item_id    text not null,
  data       jsonb not null,
  deleted    boolean not null default false,
  updated_at timestamptz not null default now(),
  primary key (user_id, kind, item_id)
);

-- Playlists (propias o compartidas con amigos).
create table if not exists public.playlists (
  id          uuid primary key default gen_random_uuid(),
  owner_id    uuid not null references auth.users (id) on delete cascade,
  name        text not null,
  description text not null default '',
  cover_url   text,
  shared      boolean not null default false,
  deleted     boolean not null default false,
  updated_at  timestamptz not null default now()
);
create index if not exists playlists_owner on public.playlists (owner_id);

-- Quién más puede ver o editar una playlist compartida.
create table if not exists public.playlist_members (
  playlist_id uuid not null references public.playlists (id) on delete cascade,
  user_id     uuid not null references auth.users (id) on delete cascade,
  role        text not null default 'editor' check (role in ('editor', 'viewer')),
  primary key (playlist_id, user_id)
);

create table if not exists public.playlist_items (
  id          bigint generated always as identity primary key,
  playlist_id uuid not null references public.playlists (id) on delete cascade,
  position    double precision not null,
  track_id    text not null,
  track       jsonb not null,
  added_by    uuid references auth.users (id) on delete set null,
  added_at    timestamptz not null default now()
);
create index if not exists playlist_items_playlist on public.playlist_items (playlist_id, position);

-- Escuchas (para estadísticas entre dispositivos y la playlist «Blend»).
create table if not exists public.plays (
  id         bigint generated always as identity primary key,
  user_id    uuid not null references auth.users (id) on delete cascade,
  track_id   text not null,
  track      jsonb not null,
  played_at  timestamptz not null,
  played_ms  integer not null,
  unique (user_id, track_id, played_at)
);
create index if not exists plays_user_time on public.plays (user_id, played_at desc);

-- Ajustes de Sonora que viajan entre dispositivos (tema, ecualizador...).
create table if not exists public.user_settings (
  user_id    uuid primary key references auth.users (id) on delete cascade,
  data       jsonb not null default '{}',
  updated_at timestamptz not null default now()
);

-- Sesiones «Jam»: escuchar juntos (cada uno reproduce en su equipo).
create table if not exists public.jam_sessions (
  id         uuid primary key default gen_random_uuid(),
  host_id    uuid not null references auth.users (id) on delete cascade,
  state      jsonb not null default '{}',
  ended      boolean not null default false,
  updated_at timestamptz not null default now()
);

create table if not exists public.jam_members (
  jam_id    uuid not null references public.jam_sessions (id) on delete cascade,
  user_id   uuid not null references auth.users (id) on delete cascade,
  joined_at timestamptz not null default now(),
  primary key (jam_id, user_id)
);

alter table public.profiles         enable row level security;
alter table public.friendships      enable row level security;
alter table public.library_items    enable row level security;
alter table public.playlists        enable row level security;
alter table public.playlist_members enable row level security;
alter table public.playlist_items   enable row level security;
alter table public.plays            enable row level security;
alter table public.user_settings    enable row level security;
alter table public.jam_sessions     enable row level security;
alter table public.jam_members      enable row level security;
