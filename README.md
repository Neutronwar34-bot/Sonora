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

## Lo que te pedirá más adelante

Solo en la fase 3 (herramienta de sincronización), y es opcional:

- **Spotify:** crea una app gratis en https://developer.spotify.com/dashboard, añade como Redirect URI `http://127.0.0.1:43210/callback` y copia el Client ID en los ajustes de Sonora.
- **YouTube (API oficial):** crea un proyecto en Google Cloud Console, activa "YouTube Data API v3" y crea credenciales OAuth de tipo "App de escritorio". Esto solo hace falta si quieres el modo de sincronización oficial. El modo alternativo usa tu sesión de YouTube Music y no necesita nada de esto.

Para las funciones con sesión de YouTube Music, usa preferiblemente una cuenta de Google secundaria.

## Aviso

Sonora usa la API interna de YouTube Music y descarga audio, lo que va contra los términos de servicio de YouTube. Es un proyecto para uso personal: no lo publiques en tiendas ni lo monetices. Más detalles en `docs/04-legal-y-riesgos.md`.
