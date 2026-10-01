-- Sonora en la nube — 6: «Conectar» (controlar la música entre tus dispositivos).
-- Cada instalación de Sonora (PC, celular) se registra como dispositivo de tu
-- cuenta y publica qué está sonando. Desde cualquiera puedes ver y controlar
-- lo que suena en los otros, o pasarte la música («Reproducir aquí»).
-- Crea dos tablas y ya les activa RLS: si el editor pregunta, elegir
-- «Run and enable RLS». Se puede volver a ejecutar sin romper nada.

-- Un dispositivo por instalación. `state` = {track, position_ms, playing,
-- volume}; `state_at` = cuándo se publicó; `last_seen` dice si está encendido.
create table if not exists public.devices (
  id         uuid primary key,
  user_id    uuid not null references auth.users (id) on delete cascade,
  name       text not null default '',
  kind       text not null default 'desktop' check (kind in ('desktop', 'mobile')),
  state      jsonb not null default '{}',
  state_at   timestamptz not null default now(),
  last_seen  timestamptz not null default now()
);
alter table public.devices add column if not exists state_at timestamptz not null default now();
create index if not exists devices_user on public.devices (user_id, last_seen desc);

-- Órdenes de un dispositivo a otro de la misma cuenta (pausar, siguiente,
-- volumen, poner una canción, transferir...). El destino las borra al leerlas.
create table if not exists public.device_commands (
  id            bigint generated always as identity primary key,
  user_id       uuid not null references auth.users (id) on delete cascade,
  target_device uuid not null references public.devices (id) on delete cascade,
  from_device   uuid,
  command       jsonb not null,
  created_at    timestamptz not null default now()
);
create index if not exists device_commands_target on public.device_commands (target_device, id);

alter table public.devices         enable row level security;
alter table public.device_commands enable row level security;

-- RLS: cada cuenta solo ve y toca sus propios dispositivos y órdenes.
drop policy if exists "dispositivos propios" on public.devices;
create policy "dispositivos propios" on public.devices
  for all to authenticated using (user_id = auth.uid()) with check (user_id = auth.uid());
drop policy if exists "órdenes propias" on public.device_commands;
create policy "órdenes propias" on public.device_commands
  for all to authenticated
  using (user_id = auth.uid())
  with check (
    user_id = auth.uid()
    and exists (select 1 from public.devices d where d.id = target_device and d.user_id = auth.uid())
  );

-- Una sola llamada por ciclo: publica el estado de este dispositivo (si
-- `dev_state` es null conserva el anterior), recoge y borra sus órdenes
-- pendientes y devuelve los otros dispositivos vistos en los últimos 90 s.
-- Corre con los permisos de quien llama (RLS sigue aplicándose).
create or replace function public.connect_sync(dev uuid, dev_name text, dev_kind text, dev_state jsonb)
returns jsonb
language plpgsql
security invoker set search_path = public
as $$
declare
  cmds jsonb;
  devs jsonb;
begin
  insert into public.devices (id, user_id, name, kind, state, state_at, last_seen)
  values (dev, auth.uid(), dev_name, dev_kind, coalesce(dev_state, '{}'), now(), now())
  on conflict (id) do update
    set name = excluded.name,
        kind = excluded.kind,
        state = coalesce(dev_state, public.devices.state),
        state_at = case when dev_state is null then public.devices.state_at else now() end,
        last_seen = now()
    where public.devices.user_id = auth.uid();

  with taken as (
    delete from public.device_commands
    where target_device = dev and user_id = auth.uid()
    returning id, from_device, command, created_at
  )
  select coalesce(jsonb_agg(jsonb_build_object(
           'id', taken.id, 'from_device', taken.from_device, 'command', taken.command,
           'age_ms', (extract(epoch from now() - taken.created_at) * 1000)::bigint
         ) order by taken.id), '[]')
    into cmds
  from taken;

  -- Limpieza: órdenes que nadie recogió en un día.
  delete from public.device_commands
  where user_id = auth.uid() and created_at < now() - interval '1 day';

  select coalesce(jsonb_agg(jsonb_build_object(
           'id', d.id, 'name', d.name, 'kind', d.kind, 'state', d.state,
           'state_age_ms', (extract(epoch from now() - d.state_at) * 1000)::bigint
         ) order by d.last_seen desc), '[]')
    into devs
  from public.devices d
  where d.user_id = auth.uid() and d.id <> dev and d.last_seen > now() - interval '90 seconds';

  return jsonb_build_object('commands', cmds, 'devices', devs);
end;
$$;

-- Al cerrar Sonora: marcar el dispositivo como apagado al instante.
create or replace function public.connect_leave(dev uuid)
returns void
language sql
security invoker set search_path = public
as $$
  update public.devices set last_seen = now() - interval '1 hour'
  where id = dev and user_id = auth.uid();
$$;
