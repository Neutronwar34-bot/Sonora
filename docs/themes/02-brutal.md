# 02 · Brutal

**Esqueleto:** `editorial` · **Esquema:** claro · **Fase:** F1

## Concepto
Brutalismo web: la estructura a la vista, sin disimulo. Bordes negros gruesos, cuadrícula visible, cero esquinas redondeadas, sombras duras desplazadas, tipografía enorme y cruda. Parece hecho con HTML puro y mucha actitud. Es lo opuesto a Neo y sirve para demostrar que el motor de temas cambia la estructura, no solo el color.

## Tipografía
- Display: **Archivo** en peso 900 y ancho expandido (eje `wdth` 125 si la variante variable está disponible; si no, Archivo Black).
- Cuerpo y datos: **IBM Plex Mono** 400/600.
- Aquí las mayúsculas sí son intencionales: etiquetas de controles y cabeceras de columna en mayúsculas con Plex Mono. Títulos de página en Archivo 900 a tamaños de 64–160 px, con ajuste de línea 0.9.

## Paleta
| Token | Valor |
|---|---|
| `--bg` | `#FFFFFF` |
| `--fg` | `#000000` |
| `--accent` | `#FFE500` (amarillo señal) |
| `--danger` | `#FF2A00` |
| enlaces | `#0000EE` subrayado, visitados `#551A8B` (guiño al HTML por defecto) |

## Formas y materiales
- Todos los radios en 0.
- Bordes de 3 px negros en todo contenedor. Separadores de 3 px.
- Sombra dura: `6px 6px 0 #000`. En hover el elemento se desplaza `-3px,-3px` y la sombra crece a `9px 9px 0`. Al pulsar vuelve a `0,0` sin sombra (se "hunde").
- La cuadrícula del layout editorial se dibuja: líneas de 1 px negras entre columnas y filas.

## Layout (esqueleto editorial)
```
┌───────────────────────┬──────────────────────────────────────┐
│ SONORA                │ BUSCAR [______________________] [→]   │
├───────────┬───────────┴──────────────────────────────────────┤
│ INICIO    │                                                  │
│ BUSCAR    │   TÍTULO DE LA VISTA ENORME                      │
│ BIBLIOTECA│                                                  │
│ DESCARGAS ├──────────────────────────────────────────────────┤
│ ...       │   contenido en tabla con celdas bordeadas        │
│ PLAYLISTS │                                                  │
├───────────┴──────────────────────────────────────────────────┤
│ [PREV][ PLAY ][NEXT] ███████████░░░░░░ 02:31 / 04:10  VOL 70 │
└──────────────────────────────────────────────────────────────┘
```

## Componentes clave
- **Botones:** rectángulos con texto, no iconos: `PLAY`, `PAUSA`, `SIG`, `ANT`, `ALEATORIO`, `REPETIR`. Fondo blanco; activo en amarillo.
- **ProgressBar:** barra de 28 px de alto con borde de 3 px, relleno amarillo, y el tiempo impreso dentro en Plex Mono 600.
- **TrackRow:** fila de tabla con celdas bordeadas, número de pista en Archivo 900 a 28 px. La pista activa tiene fondo amarillo completo.
- **CoverArt:** portada en escala de grises con contraste alto (`filter: grayscale(1) contrast(1.15)` en imágenes pequeñas; es barato porque es estático). A color al pasar el ratón y la de la pista activa.
- **Menús y diálogos:** cajas con borde de 3 px y sombra dura; las opciones son filas de texto que se invierten (negro con texto blanco) al enfocarlas.
- **Inputs:** borde de 3 px, sin placeholder decorativo, cursor de bloque.

## Movimiento
`snappy`: 0–80 ms, `steps()` donde tenga sentido. Nada de fundidos suaves.

## Voz
Directa y seca, sin florituras: "Nada guardado todavía. Busca algo." / "Error de red. Reintenta."

## Detalle memorable
El **sello**: al dar me gusta aparece durante 700 ms un sello rectangular rotado -8° con la palabra `GUARDADO` en Archivo 900 sobre la fila, con borde de 3 px, y luego se desvanece. Al descargar, `DESCARGADO`.

## Accesibilidad
El foco es un contorno de 3 px `#0000EE` desplazado 3 px. Todo contraste es máximo.
