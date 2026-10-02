-- Sonora en la nube — 7: de dónde viene cada playlist (Spotify, YouTube Music
-- o Sonora), para que el celular separe la biblioteca por origen igual que el
-- PC. Solo añade una columna: no crea tablas ni cambia reglas. Ejecutar tal
-- cual («Run»). Se puede volver a ejecutar sin romper nada.

alter table public.playlists
  add column if not exists origins text[] not null default '{}';
