# 05 · Terminal

**Esqueleto:** `classic` con `shellOptions: { text: true }` · **Esquema:** oscuro · **Fase:** F2 · `wantsLevels: true`

## Concepto
Sonora como un programa de consola de fósforo verde. Todo es texto en una rejilla de caracteres, las portadas son arte ASCII y se puede manejar todo sin tocar el ratón, con atajos tipo vim y una línea de comandos.

## Tipografía
- Todo en **IBM Plex Mono** 400/600, un solo tamaño base (14 px) y la jerarquía por mayúsculas, inversión de color y marcos.
- Títulos grandes opcionales en **VT323**.
- Medidas en `ch` y `lh`: el layout es una rejilla de caracteres real.

## Variantes de color
| Token | Fósforo verde (defecto) | Ámbar |
|---|---|---|
| `--bg` | `#0B120C` | `#120D05` |
| `--fg` | `#5BF08A` | `#FFB000` |
| `--fg-muted` | `#2E7D46` | `#8A5F00` |
| `--accent` (selección) | fondo `--fg`, texto `--bg` (vídeo inverso) | idem |

## Layout
```
┌─ sonora ──────────────────────────────────────────────────────────┐
│ [1]inicio [2]buscar [3]biblioteca [4]descargas [5]sync [6]ajustes │
├─ playlists ──────┬─ biblioteca > me gusta (1 204) ───────────────┤
│ > me gusta       │  #  título                  artista      dur  │
│   para correr    │  1  Paranoid Android        Radiohead   6:23  │
│   domingo        │ >2  Idioteque               Radiohead   5:09  │
│   ...            │  3  ...                                        │
├──────────────────┴────────────────────────────────────────────────┤
│ ▶ Idioteque — Radiohead   [██████████░░░░░░░░░░] 02:31/05:09  ▁▃▅ │
│ sonora> _                                                         │
└───────────────────────────────────────────────────────────────────┘
```
Los marcos son caracteres de dibujo de cajas renderizados como texto (con un componente `Box` que calcula el ancho en `ch`).

## Componentes clave
- **CoverArt:** arte ASCII de `sonora://art/ascii/<hash>?w=48` (en listas no hay portada; en ahora suena, 48×24 caracteres).
- **ProgressBar:** `[██████████░░░░░░░░░░]` con el número de celdas según el ancho disponible; clic y teclado para buscar.
- **Transporte:** `[|<] [ > ] [>|]`, activos en vídeo inverso.
- **Niveles:** medidor de 2 canales con caracteres `▁▂▃▄▅▆▇█`, alimentado por los niveles del motor a 30 Hz.
- **Menú contextual:** caja con opciones numeradas (`1 reproducir a continuación`...) seleccionables con el número.
- **Diálogos:** caja centrada con `[ aceptar ]  [ cancelar ]`.

## Teclado
Además de los atajos globales:
| Tecla | Acción |
|---|---|
| `j` / `k` | bajar / subir |
| `g g` / `G` | inicio / final de la lista |
| `Enter` | reproducir |
| `a` | añadir a la cola |
| `n` | reproducir a continuación |
| `l` | me gusta |
| `d` | descargar |
| `/` | buscar |
| `:` | línea de comandos |
| `1`–`6` | cambiar de sección |
| `Esc` | salir del modo actual |

**Línea de comandos** (`sonora>`), con autocompletado por Tab e historial con ↑/↓: `play <búsqueda>`, `queue`, `next`, `prev`, `vol <0-100>`, `seek <mm:ss>`, `shuffle on|off`, `repeat off|all|one`, `like`, `dl`, `theme <id>`, `search <texto>`, `help`.

## Efectos
- Líneas de barrido: una capa fija con `repeating-linear-gradient` a opacidad 0.06. Estática.
- Resplandor del fósforo: `text-shadow` sutil estático. Parpadeo desactivado por defecto (opción).
- Cursor de bloque parpadeante con `steps(1)`.

## Detalle memorable
**Secuencia de arranque** al activar el tema (una vez por sesión, 400 ms, saltable con cualquier tecla): unas líneas tipo arranque de sistema con **datos reales** — número de pistas indexadas y tiempo de consulta, versión de yt-dlp, dispositivo de audio, tamaño de la caché.

## Accesibilidad
Los marcos de caracteres son decorativos (`aria-hidden`); la estructura real es semántica. La línea de comandos es opcional: todo tiene su equivalente en menús.
