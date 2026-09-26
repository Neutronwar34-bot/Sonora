# Visión del producto

## Qué es

Sonora es un reproductor de música de escritorio que:

1. Tiene **todas las funciones de uso diario de Spotify**: búsqueda, reproducción con cola, biblioteca, playlists, descubrimiento, letras, estadísticas.
2. Usa **YouTube Music como catálogo** a través de su API interna (Innertube), con yt-dlp como respaldo.
3. **No reproduce anuncios**: el audio se pide directamente al servidor de YouTube, así que los anuncios nunca se cargan. Además, SponsorBlock salta intros habladas y outros de los videoclips.
4. **Descarga música** con metadatos completos y funciona sin conexión.
5. **Exporta e importa playlists** en formatos abiertos y las **sincroniza con YouTube Music y Spotify**.
6. Trae **10 temas** que cambian la estética completa (estructura, tipografía, formas, texturas, animaciones), no solo los colores.
7. Es **extremadamente rápida**: arranque en menos de 800 ms, cambio de canción instantáneo, menos de 150 MB de RAM.

## Usuario

Una persona que escucha música muchas horas al día, está cansada de lo lento y pesado que es Spotify, quiere sus canciones descargadas y ordenadas a su manera, y quiere que el reproductor refleje su gusto estético.

## Lista completa de funciones

Fases: **F1** = MVP, **F2** = segunda versión, **F3** = tercera versión. El detalle de cada tarea está en `docs/tasks/`.

### Reproducción
| Función | Fase | Spec |
|---|---|---|
| Play/pausa, siguiente, anterior, avance, volumen, silencio | F1 | audio-engine, player-queue |
| Aleatorio y repetir (una / todas / no) | F1 | player-queue |
| Cola: reproducir a continuación, añadir a la cola, reordenar, quitar, limpiar, "a continuación de la fuente" | F1 | player-queue |
| Controles del sistema operativo (teclas multimedia, SMTC, MPRIS, MediaRemote) | F1 | integrations |
| Atajos globales configurables | F1 | ui-shell-and-views |
| Precarga de las siguientes 2 canciones (cambio instantáneo) | F1 | stream-resolver, cache |
| Transiciones sin silencio (gapless) | F2 | audio-engine |
| Crossfade de 0 a 12 s | F2 | audio-engine |
| Normalización de volumen | F2 | audio-engine |
| Ecualizador de 10 bandas con presets | F2 | audio-engine |
| Velocidad de reproducción y "modo vapor" (lento con tono grave) | F2 | audio-engine |
| Temporizador de apagado (minutos o "al terminar la canción") | F2 | player-queue |
| Autoplay tipo radio al vaciarse la cola | F2 | player-queue, discovery |
| Reproductor mini (ventana flotante) | F2 | ui-shell-and-views |
| Cambio entre audio y videoclip | F3 | ui-shell-and-views |

### Sin anuncios
| Función | Fase | Spec |
|---|---|---|
| Streaming directo sin anuncios | F1 | stream-resolver |
| SponsorBlock (`music_offtopic`) | F2 | integrations |
| Preferir versión "canción" sobre videoclip cuando existe | F2 | yt-client |

### Búsqueda
| Función | Fase | Spec |
|---|---|---|
| Búsqueda de canciones, álbumes, artistas, playlists, videos, con filtros | F1 | yt-client |
| Autocompletado | F1 | yt-client |
| Búsqueda instantánea en la biblioteca local (FTS5) | F1 | library |
| Historial de búsquedas | F2 | library |
| Paleta de comandos (Ctrl+K) | F2 | ui-shell-and-views |

### Descubrimiento
| Función | Fase | Spec |
|---|---|---|
| Páginas de artista y de álbum | F1 | yt-client |
| Inicio: feed de YouTube Music + mixes locales | F2 | discovery |
| Mixes diarios y "descubrimiento semanal" locales | F2 | discovery |
| Listas de éxitos, lanzamientos nuevos, géneros y estados de ánimo | F2 | discovery |
| Estadísticas tipo "Wrapped" (mes, año, histórico) | F3 | discovery |

### Biblioteca
| Función | Fase | Spec |
|---|---|---|
| Me gusta, álbumes guardados, artistas seguidos, historial | F1 | library |
| Orden y filtros (incluido "solo descargadas") | F1 | library |
| Carpetas de playlists | F2 | library |
| Importar archivos de música locales | F2 | library |
| Sincronizar la biblioteca de YouTube Music (con sesión) | F2 | yt-client, library |

### Playlists
| Función | Fase | Spec |
|---|---|---|
| Crear, renombrar, borrar, descripción, portada personalizada | F1 | library |
| Reordenar arrastrando, añadir desde cualquier lugar (menú contextual y arrastrar) | F1 | library, ui-shell-and-views |
| Playlists inteligentes por reglas | F2 | playlists-export |
| Detectar duplicados, fusionar playlists | F2 | playlists-export |
| Exportar/importar M3U8, XSPF, CSV, JSON | F2 | playlists-export |

### Descargas
| Función | Fase | Spec |
|---|---|---|
| Descargar canción, álbum, playlist; cola paralela | F1 | downloads |
| Etiquetas completas y carátula incrustada (M4A) | F1 | downloads |
| Modo offline | F1 | downloads |
| Formatos Opus y MP3 (ffmpeg bajo demanda) | F2 | downloads |
| Letras incrustadas y archivo .lrc | F2 | downloads, integrations |
| Gestor de almacenamiento | F2 | downloads, cache |
| Enriquecimiento con MusicBrainz/AcoustID | F3 | downloads |

### Letras e integraciones
| Función | Fase | Spec |
|---|---|---|
| Letras sincronizadas (LRCLIB) con respaldo de YouTube Music | F2 | integrations |
| Scrobbling a Last.fm y ListenBrainz | F2 | integrations |
| Discord Rich Presence | F3 | integrations |

### Sincronización
| Función | Fase | Spec |
|---|---|---|
| Importar playlists de Spotify y YouTube Music | F3 | sync |
| Exportar playlists a YouTube Music (oficial o interna) y Spotify | F3 | sync |
| Revisión manual de coincidencias dudosas | F3 | sync |

### Temas
| Función | Fase | Spec |
|---|---|---|
| Motor de temas con 4 esqueletos y pieles intercambiables | F0–F1 | theme-engine |
| Neo y Brutal | F1 | themes/01, 02 |
| Punk Zine, Ma, Terminal, Hi-Fi, Suizo | F2 | themes/03–07 |
| Win95, Vaporwave, Aurora | F3 | themes/08–10 |

## Plataformas

Escritorio (Windows, macOS, Linux) en las fases 1–3 y **Android** en la fase 4 (`tasks/fase-4-android.md`): todas las funciones, banner de reproducción en la pantalla de bloqueo y widgets. En Android no hay yt-dlp: se usa solo la ruta Innertube.

## Fuera de alcance (por ahora)

- Funciones sociales (Jam, Blend, actividad de amigos): requieren servidor.
- Spotify Connect.
- Audio lossless: no existe en YouTube.
- iOS.
- Podcasts: posible en el futuro vía YouTube, no planificado.
