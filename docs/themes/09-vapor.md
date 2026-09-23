# 09 · Vaporwave

**Esqueleto:** `windows` con `shellOptions: { chrome: "floating", taskbar: false }` · **Esquema:** oscuro · **Fase:** F3

## Concepto
Vaporwave: la nostalgia irónica de centros comerciales de los 90, atardeceres digitales, rejillas infinitas en perspectiva, bustos clásicos, palmeras, cromo y texto japonés decorativo. Paneles flotantes translúcidos en tonos pastel sobre un atardecer eterno.

## Tipografía
- Titulares: **Dela Gothic One** (soporta latino y japonés).
- Cuerpo: **Zen Maru Gothic** 400/500.
- **Texto de ancho completo:** los titulares se convierten a caracteres de ancho completo Unicode (U+FF01–U+FF5E): `ｓｏｎｏｒａ`. Función utilitaria con memo; el `aria-label` conserva el texto original.
- Subtítulos decorativos en katakana (por ejemplo, `ソノラ` bajo el logo, `音楽` en la biblioteca), siempre `aria-hidden`.

## Paleta
| Token | Valor |
|---|---|
| `--bg` | `#2B1B4A` |
| Rosa | `#FF71CE` |
| Cian | `#01CDFE` |
| Menta | `#05FFA1` |
| Lavanda | `#B967FF` |
| Amarillo pálido | `#FFFB96` |
| `--fg` | `#FFF6FD` |

## Escena de fondo
- Cielo de atardecer: gradiente vertical de varios paradas (aquí es el núcleo de la estética).
- Sol: círculo con franjas horizontales recortadas en la mitad inferior.
- **Suelo en rejilla:** un plano con líneas magenta (`linear-gradient` repetido) transformado con `perspective` + `rotateX`, desplazándose lentamente hacia el espectador con `transform: translateY` en bucle (8 s). Pausado con la ventana oculta y con `prefers-reduced-motion`.
- Siluetas: busto clásico y palmeras en SVG originales, de trazo simple.

## Paneles flotantes
- Mismo comportamiento que las ventanas de Win95 (mover, redimensionar, minimizar), sin barra de tareas: las ventanas minimizadas quedan como iconos flotantes en la parte inferior.
- Barra de título cromada: gradiente plateado con reflejo; botones redondos rosa, cian y menta.
- Cuerpo del panel: `rgba(43,27,74,.72)` con borde de 1 px rosa. **Sin `backdrop-filter`** (el fondo es una escena; la translucidez simple basta).

## Componentes clave
- **CoverArt:** portada con capa de líneas de barrido VHS y desplazamiento cromático estático (dos copias con `mix-blend-mode: screen` desplazadas 2 px en rojo y cian). Solo en portadas grandes; en listas, portada limpia con borde cian.
- **PlayButton:** triángulo cromado en un círculo rosa.
- **ProgressBar:** franja con gradiente rosa-cian y un indicador en forma de delfín pixelado (SVG original).
- **Pantalla de ahora suena:** la portada como un monitor CRT sobre un pedestal, con el busto a un lado.
- **Menús:** listas con texto de ancho completo en los títulos de sección.

## Detalle memorable
**Ｖａｐｏｒ ｍｏｄｅ:** un interruptor en el reproductor que pone la velocidad a 0,80 con cambio de tono (el "slowed" clásico del vaporwave), usando el modo de velocidad por resampleo del motor de audio. Al activarlo, la rejilla se desacelera y el sol se tiñe de lavanda.

## Rendimiento
- Solo la rejilla del suelo se anima, con `transform`.
- La escena es una sola capa fija detrás de los paneles.

## Accesibilidad
El texto de lectura (listas, letras) usa caracteres normales, nunca de ancho completo. Contraste AA en el cuerpo de los paneles.
