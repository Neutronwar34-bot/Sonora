# Fase 1 — MVP

Objetivo: un reproductor que se puede usar todos los días: buscar, reproducir con cola, biblioteca, playlists, descargas básicas, controles del sistema, dos temas completos (Neo y Brutal) y los presupuestos de rendimiento cumplidos.

## T1.1 — Cliente YTM: búsqueda (`specs/yt-client.md`)
- Transporte Innertube, visitor id, reintentos, caché `api_cache` con stale-while-revalidate.
- `search` con todos los filtros y continuación, `search_suggestions`.
- Helpers de navegación JSON y de "runs".
- Script `scripts/record-fixtures` y fixtures de búsqueda.
- **Aceptación:** tests sobre fixtures pasan; test `#[ignore]` real devuelve resultados coherentes.

## T1.2 — Resolutor de streams (`specs/stream-resolver.md`)
- `resources/innertube-clients.json` con los clientes vigentes (consultar yt-dlp).
- Ruta rápida, gestor de yt-dlp (descarga, verificación SHA-256, actualización), ruta de respaldo, caché de URLs, salud de rutas.
- **Aceptación:** resolver 10 videoIds variados (canción, videoclip, con restricción regional si es posible) con éxito; el respaldo funciona si se fuerza el fallo de la ruta rápida.

## T1.3 — Motor de audio básico (`specs/audio-engine.md`)
- `HttpRangeSource`, `FileSource`, decodificación AAC/M4A y formatos locales, resample, volumen con rampa, salida `cpal`, cambio de dispositivo.
- Play, pausa, seek, eventos de estado y posición.
- **Aceptación:** reproducir una pista desde URL y desde archivo; seek preciso (±200 ms); sin clics al pausar; test de `HttpRangeSource` con servidor local.

## T1.4 — Reproductor y cola (`specs/player-queue.md`)
- Estado en Rust, contexto + cola del usuario, siguiente/anterior, aleatorio, repetir, historial de escuchas, persistencia y restauración de la cola.
- Comandos y eventos IPC correspondientes; stores `player` y `queue` en el frontend.
- **Aceptación:** tests unitarios de la lógica de cola (todos los casos de `next`/`previous` con shuffle y repeat).

## T1.5 — Caché de audio e imágenes + precarga (`specs/cache.md`)
- Caché de audio LRU con archivos parciales, precarga de 10 s de las 2 siguientes.
- Protocolo `sonora://img` y variantes `blur` y `palette`.
- **Aceptación:** la siguiente pista precargada suena en < 100 ms tras pulsar siguiente (medido); las imágenes se sirven del disco en la segunda visita.

## T1.6 — Interfaz base: shell clásico, barra de reproducción y búsqueda
- Shell `classic` completo: barra lateral con navegación y playlists, área de contenido, barra de reproducción con todos los controles, panel de cola.
- Vista de búsqueda con autocompletado, pestañas de filtro y resultados locales arriba.
- Componente de lista de pistas virtualizada con selección múltiple, doble clic, menú contextual y arrastre (`specs/ui-shell-and-views.md`).
- **Aceptación:** buscar y reproducir desde resultados; la cola se ve y se reordena; scroll fluido en una lista de 10 000 filas de prueba.

## T1.7 — Artista, álbum y playlist remota
- `get_artist`, `get_artist_albums`, `get_album`, `get_playlist` con continuación, `get_watch_playlist` (radio) + fixtures.
- Vistas de artista, álbum y playlist remota con reproducir, aleatorio, radio, guardar, seguir.
- **Aceptación:** navegar artista → álbum → reproducir el álbum completo en orden.

## T1.8 — Biblioteca y playlists locales (`specs/library.md`)
- Me gusta, álbumes guardados, artistas seguidos, historial básico.
- Playlists: crear, renombrar, descripción, portada personalizada, borrar, duplicar, añadir desde menú y arrastre, reordenar con índice fraccional.
- Vista de biblioteca con pestañas, orden y filtros; búsqueda local FTS5.
- Consultas por rangos para listas virtualizadas.
- **Aceptación:** benchmarks de `library` dentro de presupuesto; todas las operaciones de playlist reflejadas al instante en la interfaz.

## T1.9 — Descargas básicas (`specs/downloads.md`)
- Cola persistente y reanudable, concurrencia configurable, formato M4A sin ffmpeg, etiquetado con `lofty` y carátula, estructura de carpetas, vista de descargas con progreso.
- Descargar pista, álbum y playlist. Filtro "solo descargadas". Modo offline.
- **Aceptación:** descargar un álbum, cerrar la app a mitad, reabrir y que termine; los archivos se ven con carátula y etiquetas correctas en otro reproductor; desconectar la red y reproducir lo descargado.

## T1.10 — Controles del sistema y atajos (`specs/integrations.md`)
- `souvlaki` con metadatos y carátula; teclas multimedia.
- Atajos de teclado de la app (tabla de la spec) y atajos globales opcionales.
- **Aceptación:** controlar la reproducción desde las teclas multimedia y desde el widget del sistema operativo.

## T1.11 — Ahora suena, inicio mínimo y ajustes
- Vista de ahora suena a pantalla completa.
- Inicio mínimo: recientes y accesos rápidos de la biblioteca.
- Ajustes de F1: idioma, tema, calidad, carpeta y concurrencia de descargas, caché, dispositivo de salida, región, estado de yt-dlp, diagnóstico.
- Aviso legal breve en el primer arranque.
- **Aceptación:** todas las opciones se aplican sin reiniciar.

## T1.12 — Tema Neo completo (`themes/01-neo.md`)
- Todos los detalles de la ficha, incluido el acento dinámico.
- **Aceptación:** capturas de todas las vistas revisadas contra la ficha.

## T1.13 — Esqueleto editorial + tema Brutal (`themes/02-brutal.md`)
- Shell `editorial` completo y tema Brutal con todos sus componentes y el sello.
- Selector de temas en ajustes con vista previa.
- **Aceptación:** cambiar entre Neo y Brutal en < 250 ms, sin perder la reproducción ni la vista actual; capturas revisadas.

## T1.14 — Cierre de fase: auditoría de rendimiento
- `pnpm perf` con una biblioteca de prueba de 10 000 pistas (script de siembra), en ambos temas.
- Corregir cualquier techo superado. Registrar en `docs/perf-history.md`.
- Revisar accesibilidad por teclado de todas las vistas.
- **Aceptación:** todos los presupuestos de `03-rendimiento.md` dentro del techo.
