# Fase 2 — Reproductor completo

Objetivo: paridad con Spotify en el uso diario, más letras, SponsorBlock, exportación de playlists, formatos de descarga y cinco temas nuevos.

## Audio
- **T2.1** Gapless y crossfade con dos decks (`specs/audio-engine.md`). Aceptación: test de unión sin muestras a cero; crossfade audible y desactivado dentro de álbumes en orden.
- **T2.2** Normalización (YouTube `loudnessDb` y EBU R128 para archivos) y limitador. Aceptación: dos pistas de volumen muy distinto suenan parecido.
- **T2.3** Ecualizador de 10 bandas con presets y panel en la interfaz. Velocidad por resampleo. Temporizador de apagado.
- **T2.4** Soporte Opus (`itag 251`) y nueva preferencia de formatos en el resolutor.

## Reproducción inteligente
- **T2.5** Autoplay tipo radio, aleatorio inteligente, preferir versiones de audio sobre videoclips.
- **T2.6** SponsorBlock (`specs/integrations.md`).

## Letras e integraciones
- **T2.7** Letras: LRCLIB, YouTube Music y `.lrc`; vista sincronizada con clic para saltar y ajuste de desfase.
- **T2.8** Scrobbling a Last.fm y ListenBrainz con cola sin conexión.

## Descubrimiento y biblioteca
- **T2.9** Inicio completo, mixes diarios, descubrimiento semanal, radar (`specs/discovery.md`).
- **T2.10** Explorar: éxitos, géneros y estados de ánimo, novedades.
- **T2.11** Historial de escuchas y de búsquedas; paleta de comandos (Ctrl+K).
- **T2.12** Carpetas de playlists; importación de archivos locales con vigilancia de cambios.
- **T2.13** Sesión de YouTube Music (guía de cookies o ventana de inicio de sesión) y sincronización de su biblioteca (me gusta, playlists).

## Playlists
- **T2.14** Playlists inteligentes con editor visual.
- **T2.15** Duplicados y fusión.
- **T2.16** Exportar e importar M3U8, XSPF, CSV, JSON; exportación masiva en ZIP (`specs/playlists-export.md`). La importación sin id usa un emparejador básico (el completo llega en F3; diseñarlo ya en `crates/sync` para reutilizarlo).

## Descargas y almacenamiento
- **T2.17** Gestor de ffmpeg bajo demanda; formatos Opus y MP3; letras incrustadas y `.lrc`; "mantener sincronizada" para playlists descargadas.
- **T2.18** Gestor de almacenamiento en ajustes.

## Interfaz
- **T2.19** Reproductor mini (ventana aparte).

## Temas
Cada tema: implementar según su ficha, capturas revisadas, test de temas en verde, medición de rendimiento.
- **T2.20** Punk Zine (incluye variante `duotone` en la caché).
- **T2.21** Ma (variante `reduced` del shell clásico).
- **T2.22** Terminal (variante `text` del shell clásico, arte ASCII, línea de comandos, atajos vim).
- **T2.23** Esqueleto `console` + Hi-Fi (suscripción a niveles).
- **T2.24** Suizo (4 composiciones de cartel).

## T2.25 — Cierre de fase
Auditoría de rendimiento con los 7 temas, revisión de accesibilidad, actualización de `perf-history.md`.
