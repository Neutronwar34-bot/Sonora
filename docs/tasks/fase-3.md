# Fase 3 — Sincronización, últimos temas y pulido

## Sincronización (`specs/sync.md`)
- **T3.1** Migración de tablas de sync, trait `MusicProvider`, emparejador completo (normalización, candidatos, puntuación, decisiones guardadas) con tests exhaustivos sobre casos reales (remasters, feats, live, remix, títulos en otros idiomas).
- **T3.2** Proveedor YouTube Music interno (lectura y escritura con sesión).
- **T3.3** Proveedor Spotify con OAuth PKCE en loopback. Requiere que el usuario registre su app (ver `README.md`): si no hay Client ID, marcar `[!]` y seguir.
- **T3.3b** Alternativa a la API de Spotify (por si bloquea algo o el usuario no registra app): importar playlists públicas pegando su enlace (datos públicos de la página, sin cuenta de desarrollador) y exportar a Spotify con un archivo (CSV/M3U) listo para importadores gratuitos; si la API responde 403/429 de forma persistente, la vista Sincronizar lo ofrece sola. Todo gratis y de uso personal.
- **T3.4** Proveedor YouTube Data API con OAuth y control de cuota. Mismo tratamiento si faltan credenciales.
- **T3.5** Trabajos reanudables y vista Sincronizar con pantalla de revisión e informe final.

## Temas
- **T3.6** Esqueleto `windows` + Win95.
- **T3.7** Vaporwave (chrome `floating`, modo vapor).
- **T3.8** Aurora (variante `blob` en la caché, efectos reducidos, medición de CPU obligatoria).

## Extras
- **T3.9** Estadísticas y Wrapped con tarjetas exportables en PNG, adaptadas a cada tema.
- **T3.10** Discord Rich Presence.
- **T3.11** Enriquecimiento con AcoustID y MusicBrainz.
- **T3.12** Modo video.
- **T3.13** Backup y restauración (configuración + biblioteca en ZIP).

## Distribución
- **T3.14** Instaladores para Windows (MSI/NSIS), macOS (DMG) y Linux (AppImage/deb) con `tauri build`; actualizador opcional con `tauri-plugin-updater` apuntando a releases de GitHub del usuario.
- **T3.15** `THIRD_PARTY.md` completo con licencias de dependencias, fuentes, yt-dlp y ffmpeg.

## Plataforma base y espejo (pedido del usuario, 2026-09-28; `specs/base-platform.md`)
Se hacen después de T3.15 y antes del cierre T3.16. Condición: gratis y sin Premium.
- **T3.17** Puente de sesión web de Spotify: inicio de sesión en una WebView, ventana oculta con el reproductor web y un script inyectado que usa el token y las APIs internas del propio reproductor (pathfinder y servicio de playlists). Primero un prototipo que confirme lectura y escritura con una cuenta gratuita del usuario.
- **T3.18** Ajuste «plataforma base» e importación completa desde la base (me gusta, todas las playlists, álbumes y artistas), con emparejamiento y revisión.
- **T3.19** Espejo en ambos sentidos: cola de salida persistente para cada cambio local (me gusta, playlists: nombre, descripción, portada, canciones y orden; álbumes y artistas) y sondeo de cambios remotos con resolución de conflictos.
- **T3.20** Compartir doble: enlaces de YouTube Music, Spotify y song.link (Odesli) desde el menú de pistas, álbumes y playlists.
- **T3.21** (propuesto, pendiente del visto bueno del usuario) Al reproducir una canción suelta desde la búsqueda, seguir con su radio en lugar de con el resto de resultados.

## T3.16 — Cierre final
Auditoría completa de rendimiento con los 10 temas y la biblioteca de 10 000 pistas, revisión de accesibilidad, capturas finales de todos los temas, actualización de la documentación para que refleje lo construido.
