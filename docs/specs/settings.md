# Spec: ajustes

Guardados en la tabla `settings` (clave → JSON). Valores por defecto en Rust (`Settings::default()`), expuestos por `settings_get`.

## Secciones

**Apariencia**
- Tema (selector con vista previa), variante del tema, efectos reducidos, idioma de la interfaz, tamaño de interfaz (90–130%), animaciones (según sistema / reducidas / completas).

**Reproducción**
- Crossfade (0–12 s), gapless (sí), normalización (apagada / pista / álbum) y nivel objetivo, calidad de streaming (automática / alta / ahorro), preferir versiones de audio sobre videoclips, autoplay tipo radio al terminar, reanudar al abrir, recortar silencios, dispositivo de salida, ecualizador y presets.

**Anuncios y segmentos**
- SponsorBlock activado, categorías, aviso al saltar.

**Descargas**
- Carpeta de destino, formato (M4A / Opus / MP3), calidad, descargas simultáneas, incrustar carátula, incrustar letras y guardar `.lrc`, plantilla de nombres de archivo, mantener sincronizadas las playlists descargadas.

**Almacenamiento**
- Uso por categoría, límite de caché de audio e imágenes, vaciar cachés, modo offline.

**Biblioteca**
- Carpetas de música local, reescanear.

**Cuentas y servicios**
- Sesión de YouTube Music (pegar cabeceras/cookies del navegador siguiendo una guía integrada, o iniciar sesión en una ventana del WebView que capture las cookies de music.youtube.com). Recomendación de cuenta secundaria.
- Spotify (Client ID), YouTube Data API (Client ID/secret), Last.fm, ListenBrainz, Discord, AcoustID.

**Atajos**
- Tabla editable, atajos globales on/off.

**Región**
- País para YouTube Music (`gl`) e idioma de contenido (`hl`).

**Avanzado**
- Estado de yt-dlp y ffmpeg (versión, actualizar), diagnóstico (latencias del resolutor por ruta, underruns, versión de la app), abrir carpeta de logs, exportar/importar toda la configuración y biblioteca (backup en ZIP), restablecer.
