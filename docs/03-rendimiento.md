# Rendimiento: presupuestos obligatorios

Sonora existe porque Spotify es lento. Estos presupuestos son requisitos, no aspiraciones. Se miden en CI a partir de la fase 0 y un cambio que los rompa se corrige antes de continuar.

## Presupuestos

| Métrica | Objetivo | Techo (falla CI) | Cómo se mide |
|---|---|---|---|
| Arranque en frío hasta shell interactivo | 500 ms | 800 ms | marca `app_ready` emitida tras el primer paint del shell, medida desde el inicio del proceso |
| RAM en reposo (suma de memoria privada de los procesos, incluido WebView) | 120 MB | 200 MB en Windows, 150 MB en macOS/Linux | `--perf-probe` 30 s después del arranque (ver "Cómo se mide la RAM") |
| RAM reproduciendo con biblioteca de 10 000 pistas | 160 MB | 250 MB | idem |
| CPU reproduciendo, ventana en reposo | 1 % | 3 % | media de 60 s |
| CPU con la app minimizada | ≈ 0 % extra | 1 % | la interfaz pausa animaciones y suscripciones |
| Siguiente canción precargada: clic → sonido | 50 ms | 100 ms | marca en el motor de audio |
| Primera reproducción sin caché: clic → sonido | 700 ms | 1 200 ms | idem (depende de la red; medir con red real y registrar) |
| Búsqueda local FTS5 (10 000 pistas) | 3 ms | 10 ms | benchmark `criterion` |
| Consulta de rango de 100 filas de biblioteca | 2 ms | 5 ms | benchmark |
| Scroll en lista de 10 000 filas | 60 fps | sin frames > 32 ms | traza de rendimiento manual en cada tema |
| Cambio de tema | 100 ms | 250 ms | marca en el motor de temas |
| JS inicial (gzip) | 80 KB | 120 KB | análisis del build |
| JS + CSS por tema (gzip, sin fuentes) | 30 KB | 60 KB | análisis del build |
| Fuentes por tema (woff2, subconjunto latino) | 80 KB | 150 KB | análisis del build |
| Binario instalador | 15 MB | 25 MB | build |

## Técnicas obligatorias

### Arranque
- La ventana se crea oculta y se muestra tras el primer paint del shell (sin destello blanco).
- El shell se pinta con el último estado guardado (tema, vista, pista actual) sin esperar a la red.
- La base de datos se abre en un hilo aparte; la primera consulta de la interfaz espera a que esté lista, pero el shell no.
- Nada de red en el camino crítico de arranque. La actualización de yt-dlp y del feed de inicio ocurre después.

### Reproducción
- Precarga de las 2 siguientes pistas: URL resuelta + primeros 10 s descargados en caché.
- Caché de URLs con su caducidad real (parámetro `expire`), guardada en SQLite para sobrevivir reinicios.
- Streaming HTTP por rangos de como máximo 10 MB (YouTube limita la velocidad si se piden rangos más grandes).
- Posición enviada por Channel a 4 Hz; la interfaz interpola con `requestAnimationFrame` solo mientras la barra es visible.

### Interfaz
- Todas las listas de más de 50 elementos virtualizadas.
- La interfaz pide filas por rangos (`library_tracks_range(offset, limit)`), nunca listas completas.
- Imágenes por `sonora://img/<hash>?s=<tamaño>`: Rust descarga el tamaño exacto (las miniaturas de YouTube Music aceptan sufijos `=wN-hN`), las guarda en disco y las sirve con cabeceras de caché. En el DOM: `loading="lazy"`, `decoding="async"`, ancho y alto fijos.
- Vistas y temas cargados con `import()` dinámico.
- Suscripciones a eventos de alta frecuencia (posición, niveles) solo mientras el componente que las usa está montado y visible.
- Cuando la ventana se oculta o minimiza: pausar animaciones CSS (`animation-play-state`), dejar de pedir niveles y posición.
- Evitar `backdrop-filter` y `filter: blur()` sobre áreas grandes; el tema Aurora usa imágenes pre-desenfocadas desde Rust.

### Datos
- SQLite en modo WAL, `synchronous=NORMAL`, `mmap_size` de 256 MB, `cache_size` razonable, sentencias preparadas cacheadas.
- Índices para cada consulta de la interfaz (ver `specs/library.md`).
- Respuestas de YouTube Music cacheadas con stale-while-revalidate (se muestra la caché y se refresca detrás).

## Cómo se mide la RAM

La métrica es la **memoria privada** sumada sobre el proceso de Sonora y todos sus descendientes (los procesos del WebView): *working set* privado en Windows (lo que muestra el Administrador de tareas, contado con `QueryWorkingSet`) y PSS en Linux. En macOS, mientras no se implemente `phys_footprint`, se usa RSS.

No se usa la suma de *working sets*/RSS: cada proceso del WebView mapea las mismas bibliotecas de Chromium/WebKit y esa suma las cuenta una vez por proceso. En la primera medición (Windows 10, 7 procesos) la suma de *working sets* era 313 MB y la memoria privada real 79 MB. El informe muestra ambas cifras; el presupuesto se aplica a la privada.

## Máquina de referencia

Los tiempos dependen mucho del hardware. El historial (`docs/perf-history.md`) indica siempre la máquina. El arranque tiene dos partes: la creación de la ventana con el WebView (coste de la plataforma, no controlable desde el código de la app más allá de no hacer trabajo antes) y la interfaz (desde que existe el WebView hasta `app_ready`). El informe las muestra por separado.

## Herramientas

- `pnpm perf`: compila en release, arranca la app con `--perf-probe` (un arranque de calentamiento si no existe `target/perf-data`, y luego 3 mediciones de las que se toma la mediana), que registra las marcas, mide RAM/CPU (a partir de la fase 1, también reproduce una pista de prueba desde caché) y escribe `perf-report.json`. Luego compara con esta tabla y falla si se supera un techo. `bundle-report.json` recoge los tamaños.
- Benchmarks `criterion` en `crates/library` y `crates/cache`.
- `rollup-plugin-visualizer` o equivalente para revisar el tamaño del bundle.
- Resultados guardados en `docs/perf-history.md` (una línea por medición relevante) para detectar regresiones graduales.
