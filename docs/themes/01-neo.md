# 01 · Neo

**Esqueleto:** `classic` · **Esquema:** oscuro · **Fase:** F1 · `wantsPalette: true`

## Concepto
El punto de partida familiar: un reproductor moderno, denso y rápido que cualquiera que venga de Spotify entiende en un segundo. Lo que lo distingue es que **se tiñe con cada canción**: el acento y el campo de color de la cabecera salen de la portada que suena o de la página que se mira.

## Tipografía
- Display y cuerpo: **Bricolage Grotesque** (variable) para títulos de página y nombres grandes; **Onest** para todo lo demás.
- Escala: 12 / 13 / 14 (cuerpo) / 16 / 20 / 28 / 48 / 72. Títulos de página en 48–72 con tracking −0.02em.
- Números en tiempo y duraciones: `font-variant-numeric: tabular-nums`.

## Paleta
| Token | Valor |
|---|---|
| `--bg` | `#0E1116` (grafito azulado) |
| `--bg-elevated` | `#161A21` |
| `--bg-sunken` | `#090B0F` |
| `--fg` | `#ECEEF2` |
| `--fg-muted` | `#9AA3B2` |
| `--border` | `#252B35` |
| `--accent` (reposo) | `#7D95FF` |
| `--accent` (dinámico) | color de la paleta de la portada con luminancia ajustada a L* 65–75 para contraste sobre `--bg` |

El acento dinámico viene de `sonora://art/palette/<hash>`. Transición de color de 600 ms al cambiar de pista (solo propiedades de color en elementos pequeños; el campo de cabecera cambia por opacidad entre dos capas).

## Formas
- Radios: 6 (portadas pequeñas), 10 (tarjetas, menús), 999 (botón de play, chips).
- Sin sombras salvo en menús y diálogos (una sola sombra definida).
- Densidad compacta: filas de 52 px.

## Componentes clave
- **Cabecera de página** (álbum, artista, playlist): campo de color de ~320 px de alto hecho con la imagen pre-desenfocada (`sonora://art/blur/`) al 60% sobre `--bg`, con la portada a 232 px y el título grande a su derecha.
- **PlayButton:** círculo de 48 px relleno de `--accent` con triángulo en `--bg`. En hover escala 1.04.
- **ProgressBar:** línea de 4 px en `--border`, parte reproducida en `--fg`; en hover crece a 6 px, se tiñe de `--accent` y aparece el tirador.
- **TrackRow:** número que se convierte en icono de play al pasar el ratón; la pista que suena muestra un ecualizador animado de 3 barras (CSS, `transform: scaleY`) y el título en `--accent`.
- **NowPlaying:** portada grande centrada sobre el campo de color, letras debajo con la línea activa en `--fg` y el resto en `--fg-muted`.

## Movimiento
`subtle`: 120–200 ms, `cubic-bezier(.2,.8,.2,1)`. Nada de entradas animadas al cargar vistas.

## Detalle memorable
El tinte por canción: toda la interfaz respira el color de lo que suena, sin distraer.

## Rendimiento
- El campo de color usa la variante desenfocada de 64 px escalada; nunca `filter: blur()`.
- La extracción de paleta ocurre en Rust y se cachea.
