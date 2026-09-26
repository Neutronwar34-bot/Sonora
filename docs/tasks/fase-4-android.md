# Fase 4 — Android

Decisión del usuario (2026-09-26): Sonora también debe funcionar en Android, con todas sus funciones, el banner de reproducción en la pantalla de bloqueo y widgets en la pantalla de inicio. iOS queda fuera.

Estrategia: Tauri 2 móvil (el mismo núcleo en Rust y la misma interfaz SolidJS). Lo específico de Android va en un plugin propio de Tauri (Kotlin) y en código Rust con `cfg(target_os = "android")`. Mientras se construyen las fases 1–3, no introducir decisiones que bloqueen este port (nada exclusivo de escritorio fuera de `cfg`).

## Base
- **T4.1** Toolchain Android dentro de `D:\Repositorios\Reproductor musica` (SDK, NDK, JDK, targets `aarch64-linux-android` y `x86_64-linux-android`), `pnpm tauri android init`, compilación de todos los crates para Android, arranque en emulador y en un teléfono real. Rutas de datos y caché de la app (almacenamiento interno) y carpeta de descargas (MediaStore/`Music/Sonora`).
- **T4.2** Audio: salida con `cpal` sobre AAudio/Oboe, foco de audio (pausar con llamadas y otras apps, bajar volumen con notificaciones), pausa al desconectar auriculares (`ACTION_AUDIO_BECOMING_NOISY`).
- **T4.3** Resolución de streams en Android: ruta rápida Innertube (Rust puro). yt-dlp no está disponible: el respaldo se desactiva y se documenta; si la ruta rápida falla, reintentar con otros clientes y mostrar error claro.

## Reproducción en segundo plano y sistema
- **T4.4** Servicio en primer plano (`MediaSessionService` / Media3) que mantiene viva la reproducción con la pantalla apagada; el motor de Rust sigue siendo la fuente de verdad.
- **T4.5** Banner en la pantalla de bloqueo y notificación multimedia: carátula, título, artista, progreso con búsqueda, reproducir/pausa/siguiente/anterior y me gusta. Botones de auriculares Bluetooth y Android Auto básico (navegación de la biblioteca opcional).
- **T4.6** Widgets de la pantalla de inicio (Glance/AppWidget): widget pequeño (carátula + reproducir/pausa + siguiente) y mediano (además título, artista, anterior y me gusta), actualizados por eventos del reproductor sin despertar la app innecesariamente.

## Interfaz y funciones
- **T4.7** Interfaz táctil: shell `mobile` (navegación inferior, mini reproductor, ahora suena a pantalla completa con gestos, menús contextuales por pulsación larga y hojas inferiores en lugar de clic derecho, arrastrar para reordenar con asa). Los temas declaran variante móvil de sus tokens; los que no, usan la base.
- **T4.8** Todas las funciones de escritorio en Android: búsqueda, biblioteca, playlists, descargas (con permisos y notificación de progreso), modo offline, letras, estadísticas, sincronización (OAuth por navegador del sistema con deep link), ajustes. Sin atajos globales.
- **T4.9** Rendimiento en gama media: arranque en frío, RAM y batería (sin sondeos con la pantalla apagada). Presupuestos propios de Android en `03-rendimiento.md`.
- **T4.10** Empaquetado: APK/AAB firmados, icono adaptativo, instalación en el teléfono del usuario; actualizaciones fuera de Play Store documentadas.

**Aceptación de fase:** en un teléfono Android real: buscar y reproducir, bloquear la pantalla y controlar desde el banner y desde un widget, descargar un álbum y escucharlo sin conexión.
