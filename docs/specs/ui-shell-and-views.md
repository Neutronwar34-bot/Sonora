# Spec: interfaz, vistas y navegación

## Capas del frontend
1. **`ipc/`**: bindings generados por `tauri-specta` + wrappers tipados. Único lugar que llama `invoke`/`listen`.
2. **`stores/`**: estado reactivo (`createStore`) alimentado por eventos: `player`, `queue`, `library`, `search`, `downloads`, `settings`, `ui` (vista actual, paneles abiertos, selección).
3. **`hooks/`**: lógica headless reutilizable por todos los temas: `usePlayback()`, `useQueue()`, `useTrackList(source)` (virtualización + selección múltiple + arrastre), `useContextMenu()`, `useLyrics()`, `useSearch()`, `useShortcuts()`, `useLevels()`.
4. **`shells/`**: los 4 esqueletos de layout. Deciden dónde va cada región.
5. **`views/`**: el contenido de cada ruta, compuesto con *slots* (ver `theme-engine.md`), sin estética propia.
6. **`themes/`**: tokens, CSS y componentes que sustituyen slots.

## Regiones que todo shell debe ofrecer
- Navegación (inicio, buscar, biblioteca, descargas, sincronizar, estadísticas, ajustes) y lista de playlists/carpetas.
- Área de contenido (rutas).
- Controles de reproducción (transporte, progreso, volumen, aleatorio, repetir, me gusta, cola, letras, dispositivo).
- Panel "ahora suena" (portada grande, información, letras, cola).
- Zona de notificaciones (toasts).

## Rutas y vistas

| Ruta | Vista | Fase |
|---|---|---|
| `/` | Inicio | F1 (mínimo: recientes y biblioteca) → F2 completo |
| `/search?q=&f=` | Búsqueda con pestañas de filtro; resultados locales arriba | F1 |
| `/artist/:id` | Artista: cabecera, top canciones, álbumes, sencillos, videos, similares, botón seguir, radio del artista | F1 |
| `/album/:id` | Álbum: pistas, año, duración, guardar, descargar | F1 |
| `/playlist/:id` | Playlist local o remota: editar, reordenar, descargar, exportar, sincronizar | F1 |
| `/library` | Biblioteca: pestañas playlists, álbumes, artistas, canciones; orden y filtros | F1 |
| `/liked` | Me gusta | F1 |
| `/downloads` | Descargas: cola activa y descargado | F1 |
| `/history` | Historial de escuchas | F2 |
| `/explore` | Éxitos, géneros, estados de ánimo, novedades | F2 |
| `/stats` | Estadísticas y Wrapped | F3 |
| `/sync` | Sincronización | F3 |
| `/settings/*` | Ajustes (ver `settings.md`), incluido selector de temas con vista previa | F1 |
| `/now-playing` | Ahora suena a pantalla completa (portada, letras, cola) | F1 |

## Lista de pistas (componente crítico)
- Virtualizada (`@tanstack/solid-virtual`), altura de fila fija por tema (declarada en el manifiesto) para evitar medir.
- Pide filas por rangos al store (que pide a Rust por IPC con un overscan de 1 pantalla).
- Selección múltiple: clic, Ctrl/Cmd+clic, Shift+clic, Ctrl+A.
- Doble clic o Enter: reproducir desde esa fila con el contexto de la lista.
- Arrastrar filas: a otra playlist en la barra lateral, a la cola, o reordenar dentro de la playlist.
- Menú contextual (clic derecho o tecla de menú): reproducir a continuación, añadir a la cola, añadir a playlist (submenú con búsqueda), me gusta, descargar, ir al artista, ir al álbum, iniciar radio, compartir (copiar enlace de YouTube Music), quitar de esta playlist, ver créditos.
- Columnas por tema: número/animación de reproduciendo, portada, título + artistas, álbum, fecha añadida, duración, indicador de descargada.

## Atajos de teclado (por defecto, configurables)

| Acción | Atajo |
|---|---|
| Play/pausa | Espacio |
| Siguiente / anterior | Ctrl+→ / Ctrl+← |
| Avanzar / retroceder 5 s | Shift+→ / Shift+← |
| Volumen + / − | Ctrl+↑ / Ctrl+↓ |
| Silencio | M |
| Me gusta | Ctrl+L |
| Aleatorio / repetir | Ctrl+S / Ctrl+R |
| Buscar | Ctrl+F o / |
| Paleta de comandos | Ctrl+K |
| Cola | Ctrl+Shift+Q |
| Letras | Ctrl+Shift+L |
| Ahora suena | Ctrl+Shift+N |
| Atrás / adelante en navegación | Alt+← / Alt+→ |
| Ajustes | Ctrl+, |

(En macOS, Ctrl → Cmd.) El tema Terminal añade atajos tipo vim (ver su ficha).

## Paleta de comandos (F2)
Ctrl+K abre una búsqueda unificada: acciones ("activar aleatorio", "cambiar a tema Brutal", "ir a descargas"), playlists, pistas de la biblioteca y búsqueda remota. Navegable solo con teclado.

## Reproductor mini (F2)
Segunda ventana Tauri sin bordes, siempre visible, redimensionable, que comparte el store por eventos. Contenido: portada, título, transporte, progreso. Cada tema define su versión del mini reproductor.

## Modo video (F3)
Botón "video" en ahora suena: sustituye la portada por el video. Para no romper el motor de audio, el video se reproduce en un `<video>` silenciado sincronizado con la posición del motor (resincronización si el desfase supera 150 ms). Stream de video resuelto aparte (formato solo video, 360p–720p según ajuste).

## Accesibilidad (mínimo en todos los temas)
- Todo operable con teclado, foco visible siempre.
- Roles ARIA en listas, controles de reproducción y menús.
- `prefers-reduced-motion` desactiva animaciones no esenciales.
- Contraste AA en textos principales. Los temas que por estética no lo alcanzan en elementos decorativos deben alcanzarlo en títulos, controles y texto de lectura.

## Estados vacíos y errores
Cada vista define su estado vacío con una acción concreta ("Tu biblioteca está vacía. Busca una canción y pulsa el corazón para guardarla.") y sus errores con causa y solución ("Sin conexión. Mostrando solo música descargada."). Los textos siguen la voz del tema cuando este la define.
