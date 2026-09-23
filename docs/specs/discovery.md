# Spec: descubrimiento y estadísticas

## Inicio (F2)
Composición de la vista de inicio, en este orden:
1. **Saludo y accesos rápidos:** 6–8 elementos recientes (playlists, álbumes, artistas, mixes) de la biblioteca local. Instantáneo, sin red.
2. **Tus mixes:** mixes diarios generados localmente (ver abajo).
3. **Estanterías de YouTube Music** (`get_home`): con sesión, personalizadas; sin sesión, genéricas por país. Desde caché con revalidación.
4. **Lanzamientos nuevos** de artistas seguidos (cruce de `get_artist_albums` de artistas seguidos, refrescado cada 12 h en segundo plano, máx. 20 artistas por ciclo).

## Mixes locales (F2)
- **Mixes diarios (hasta 6):**
  1. Tomar las escuchas de los últimos 60 días, ponderadas por recencia (vida media 14 días) y restando saltos.
  2. Agrupar artistas por co-ocurrencia en sesiones (escuchas separadas < 30 min) con un clustering simple (componentes conexas sobre un grafo con umbral de peso, o k-medoids ligero).
  3. Por cada grupo: 50% pistas conocidas del grupo, 50% pistas nuevas tomadas de radios de YouTube Music (`get_watch_playlist(radio)`) sembradas con las 3 pistas más escuchadas del grupo.
  4. 50 pistas por mix, sin repetir artista más de 3 veces seguidas. Regenerados una vez al día.
- **Descubrimiento semanal:** 30 pistas nunca escuchadas, de radios de los 10 artistas top del último mes, excluyendo artistas ya muy escuchados. Regenerado los lunes.
- **Radar de novedades:** lanzamientos de las últimas 2 semanas de artistas seguidos o muy escuchados.
- Los mixes se guardan como playlists del sistema (no editables, se pueden "guardar como copia").

## Explorar (F2)
- Listas de éxitos por país (`get_charts`), géneros y estados de ánimo (`get_mood_categories` → `get_mood_playlists`), lanzamientos nuevos (`get_new_releases`).

## Estadísticas "Wrapped" (F3)
Todo con SQL sobre `plays`:
- Minutos escuchados, pistas y artistas distintos por periodo (semana, mes, año, histórico).
- Top 50 pistas, top 20 artistas, top 20 álbumes.
- Racha de días seguidos, hora del día con más escucha, día de la semana.
- "Descubrimientos": artistas escuchados por primera vez en el periodo.
- Vista de resumen anual con tarjetas a pantalla completa, adaptada por cada tema, exportables como imagen PNG (render en un canvas).
