# 07 · Suizo

**Esqueleto:** `editorial` · **Esquema:** claro · **Fase:** F2

## Concepto
El estilo tipográfico internacional de los carteles suizos de los 50 y 60: retícula rigurosa, grotesca enorme, alineación a la izquierda, asimetría calculada y el rojo como único color. Cada álbum y cada artista se presenta como un cartel.

## Tipografía
- Una sola familia: **Inter Tight** en 400, 700 y 900.
- Titulares gigantes: `clamp(56px, 9vw, 180px)`, interletraje −0.04em, interlineado 0.88.
- Texto a la izquierda, bandera derecha, sin justificar, sin cortes de palabra en titulares.
- Números en `tabular-nums`, y los números de pista grandes forman parte de la composición.

## Paleta
| Token | Valor |
|---|---|
| `--bg` | `#FFFFFF` |
| `--fg` | `#000000` |
| `--accent` | `#E3001B` |
| `--fg-muted` | `#6B6B6B` |
| `--bg-sunken` | `#EDEDED` |

Nada más. Sin sombras, sin radios, sin texturas.

## Retícula
- 12 columnas con medianil de 24 px y márgenes de 48 px. Módulo vertical de 8 px.
- Todo elemento se alinea a la retícula. Opción en ajustes del tema: "mostrar retícula" (líneas rojas finas encima).

## Composición
- **Navegación:** índice tipográfico arriba a la izquierda, en 14 px 700, en columna. La sección actual en rojo.
- **Portada de álbum y artista:** cartel. Hay **4 composiciones** distintas (portada a la izquierda con el título cruzando columnas; título vertical gigante con portada pequeña abajo a la derecha; portada a sangre en 8 columnas con título encima; título en dos líneas de distinto tamaño con la lista de pistas numerada al lado). La composición se elige de forma determinista por el id, así que cada álbum tiene "su" cartel siempre igual.
- **Listas:** filas separadas por filetes de 1 px negros; número de pista a 48 px en 900 en una columna propia.
- **Reproductor:** franja inferior en una fila de la retícula: título en 700, artista en 400, tiempo en `tabular-nums`, y la barra de progreso como una **línea roja de 6 px** que recorre las 12 columnas.

## Componentes clave
- **PlayButton:** cuadrado negro de 48 px con triángulo blanco; en reproducción, el cuadrado se vuelve rojo.
- **CoverArt:** sin bordes ni sombras, siempre alineada a columnas.
- **Botones:** texto en 700 con subrayado de 2 px al pasar el ratón; el botón principal es un bloque negro.
- **Iconos:** mínimos, geométricos (solo cuadrados, triángulos y líneas de 2 px).

## Movimiento
Desplazamientos horizontales precisos: 180 ms, `cubic-bezier(.6,0,.2,1)`. Las vistas entran deslizándose una columna.

## Detalle memorable
El **cartel del álbum**: cada página de álbum es una composición distinta y reconocible.

## Accesibilidad
Contraste máximo. El rojo nunca es el único indicador de estado (va acompañado de peso o forma).
