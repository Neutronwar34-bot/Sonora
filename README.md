# Sonora

Reproductor de música de escritorio (Windows, macOS, Linux) con catálogo de YouTube Music, sin anuncios, con descargas, playlists exportables, sincronización con YouTube Music y Spotify, y 10 temas con estéticas completamente distintas. Diseñado para ser muchísimo más rápido que Spotify.

Esta carpeta contiene la especificación completa para que Claude Code construya el proyecto por fases.

## Antes de empezar

Instala en tu equipo:

1. **Rust** (estable) desde https://rustup.rs
2. **Node.js 20+** y **pnpm** (`npm install -g pnpm`)
3. **Requisitos de Tauri 2** para tu sistema operativo: https://v2.tauri.app/start/prerequisites/
   - Windows: Microsoft C++ Build Tools y WebView2 (ya viene en Windows 10/11).
   - macOS: Xcode Command Line Tools.
   - Linux: webkit2gtk y dependencias listadas en esa página.
4. **Git**, e inicializa el repo: `git init` dentro de esta carpeta.
5. **Claude Code** instalado.

No necesitas instalar yt-dlp ni ffmpeg: la app los descarga y actualiza sola.

## Cómo arrancar

1. Abre una terminal en esta carpeta.
2. Ejecuta `claude`.
3. Pega el contenido de `PROMPT_INICIAL.md`.

Claude Code lee `CLAUDE.md`, sigue las tareas en `docs/tasks/` y va marcando el avance en `docs/PROGRESS.md`. Si la sesión se corta o se llena el contexto, abre una sesión nueva y escribe: **"continúa"**. Retomará desde `PROGRESS.md`.

## Qué hace (fases 1 a 3)

- Catálogo de YouTube Music sin anuncios: búsqueda, artistas, álbumes, radios, letras sincronizadas, mixes diarios, descubrimiento semanal y radar de novedades.
- Audio propio en Rust: sin cortes entre canciones, crossfade, normalización de volumen, ecualizador, velocidad, SponsorBlock y **modo video** (el videoclip en «ahora suena», sincronizado con el audio).
- Biblioteca local: me gusta, playlists (carpetas, portadas, inteligentes, duplicados y fusión), historial, archivos de tu disco y **descargas** (M4A, Opus, MP3) con etiquetas completas; **metadatos con AcoustID y MusicBrainz**.
- **Plataforma base y espejo:** elige Spotify (o YouTube Music) como base. Tu biblioteca se trae entera y se mantiene igual en ambos sentidos: me gusta, playlists (canciones, orden, nombre, descripción y portada), álbumes y artistas. **Con Spotify no hace falta Premium ni crear ninguna app:** basta con iniciar sesión.
- Sincronizar playlists sueltas entre Sonora, YouTube Music, YouTube y Spotify, con revisión de coincidencias dudosas; exportar e importar en CSV, M3U y XSPF.
- **Compartir doble:** enlaces de YouTube Music, Spotify y song.link, que abre en cualquier plataforma.
- **Estadísticas y Wrapped** con tarjetas exportables como imagen, adaptadas a cada tema.
- Scrobbling (Last.fm, ListenBrainz), **Discord Rich Presence**, controles multimedia del sistema, atajos globales, mini reproductor y paleta de comandos.
- **Copia de seguridad y restauración** de toda la biblioteca en un ZIP, e instaladores con actualizador opcional.
- 10 temas: Neo, Brutal, Punk Zine, Ma, Terminal, Hi-Fi, Suizo, Win95, Vaporwave y Aurora.

## Instalar

- **PC (Windows):** ejecuta `Sonora_<versión>_x64-setup.exe`. Una versión nueva se instala encima y conserva tu biblioteca.
- **Android (8.0 o superior):** copia `Sonora-<versión>.apk` al teléfono y ábrelo. La primera vez Android pide permitir «instalar apps desconocidas» para el explorador de archivos o el navegador que uses. Las versiones nuevas se instalan igual, encima. Al abrirla, acepta las notificaciones: son los controles de la pantalla de bloqueo.
- En el teléfono, YouTube Music y Spotify se conectan desde el PC: entra con la misma **cuenta de Sonora** en los dos y la biblioteca llega sola.

## Versión web

La misma interfaz en el navegador, para probar o meterla en otra página (RASTER): `pnpm dev:web` en desarrollo, `pnpm build:web` para publicarla en Cloudflare Pages o Vercel. Cómo funciona, qué no incluye y su API para incrustarla: [web/README.md](web/README.md).

## Cuentas y claves opcionales

Todo es gratis. Se configuran en **Ajustes → Cuentas**, y la app explica cada paso:

- **Spotify:** «Iniciar sesión en Spotify» (sesión del reproductor web). Como alternativa, tu propia app de desarrollador, que requiere Premium.
- **YouTube Music:** iniciar sesión, preferiblemente con una cuenta de Google secundaria.
- **YouTube Data API**, **Last.fm**, **ListenBrainz**, **Discord** (Application ID de una app gratuita) y **AcoustID** (clave gratuita): opcionales.

Las contraseñas, tokens y cookies se guardan solo en el llavero del sistema, nunca en archivos de Sonora.

## Nube (Supabase)

La carpeta `supabase/` tiene los scripts para crear la base de datos de cuentas, amigos, playlists compartidas y sesiones «Jam». Se ejecutan una vez, en orden, en el SQL Editor de Supabase (ver `supabase/LEEME.md`). La app solo usa la URL del proyecto y la clave **publishable**; nunca la clave secreta ni la *service_role*.

## Aviso

Sonora usa la API interna de YouTube Music y descarga audio, lo que va contra los términos de servicio de YouTube. Es un proyecto para uso personal: no lo publiques en tiendas ni lo monetices. Más detalles en `docs/04-legal-y-riesgos.md`.
