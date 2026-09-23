# 03 · Punk Zine

**Esqueleto:** `editorial` · **Esquema:** claro (papel) · **Fase:** F2

## Concepto
Un fanzine punk hecho a mano con fotocopiadora, tijeras y cinta adhesiva. Todo está un poco torcido, pegado encima de otra cosa, con tinta que se come el papel. Energía DIY, pero con una cuadrícula de fondo que lo mantiene usable.

## Tipografía
- Titulares: estilo **nota de rescate** — cada letra de un título se compone con una de 4 fuentes: **Anton**, **Special Elite**, **Bungee** y **Rubik Mono One**, con fondo de recorte (papel blanco, negro o rosa) y rotación de −6° a 6°. La elección por letra es **determinista** (hash del texto + índice), así que el mismo título siempre se ve igual y no cambia en cada render.
- Solo se aplica a títulos de página y a títulos grandes (máx. ~40 caracteres). Textos largos usan una sola fuente.
- Cuerpo: **Special Elite** (máquina de escribir).
- Datos (duraciones, contadores): **Rubik Mono One** pequeño.

## Paleta
| Token | Valor |
|---|---|
| `--bg` | `#EDEAE0` (papel de fotocopia) |
| `--fg` | `#141414` (tóner) |
| `--accent` | `#FF3EA5` (rosa fosforito) |
| `--accent-2` | `#D7FF3A` (amarillo ácido, solo para resaltador) |
| `--fg-muted` | `#5B5852` |

## Materiales y texturas
- Una textura de ruido de fotocopia en escala de grises (PNG en mosaico, ≤ 15 KB) sobre todo el fondo con `mix-blend-mode: multiply` y opacidad 0.35.
- Semitono: `radial-gradient` repetido (puntos de 1,5 px cada 6 px) en bloques de acento.
- **Cinta adhesiva:** pseudo-elementos semitransparentes (`rgba(255,255,230,.6)`) con bordes dentados (`clip-path` poligonal) en las esquinas de las tarjetas.
- Tarjetas y portadas rotadas entre −2° y 2° de forma determinista por id.
- **Portadas en duotono** negro/rosa, procesadas en Rust: añadir la variante `sonora://art/duotone/<hash>?a=141414&b=FF3EA5` al módulo `cache` (umbral + mapa de dos colores). A color solo la portada que suena.

## Componentes clave
- **PlayButton:** estrella irregular dibujada a mano (SVG) en rosa con borde de tinta.
- **ProgressBar:** tira de cinta de carrocero rasgada; la parte reproducida está pintada con resaltador amarillo ácido de bordes irregulares (máscara SVG).
- **TrackRow:** línea mecanografiada. La pista activa aparece rodeada con un círculo de rotulador rosa (trazo SVG dibujado con `stroke-dashoffset`, una sola vez).
- **Separadores:** líneas de tijera `✂ - - - - - -`.
- **Botones secundarios:** recortes de papel con texto en Special Elite y sombra dura desplazada en negro.
- **Iconos:** set propio dibujado a mano en SVG (trazo irregular, 2 px).

## Movimiento
`playful` pero corto: las tarjetas "caen" 4 px y rotan 1° al pasar el ratón; 150 ms. Nada de animaciones continuas salvo el círculo de la pista activa al aparecer.

## Voz
Voz de fanzine en los estados vacíos y avisos: "Aquí no hay nada. Ve a buscar ruido." / "Se cayó la conexión. Tus descargas siguen sonando."

## Detalle memorable
Los titulares en nota de rescate. Todo lo demás acompaña.

## Rendimiento
- Los títulos en nota de rescate se generan una vez por texto (memo) y se renderizan como spans sin fuentes extra fuera de las 4.
- Rotaciones estáticas; la textura de fondo es una sola capa fija (`position: fixed` con `pointer-events: none`).
- Presupuesto de fuentes: las 4 fuentes con subconjunto latino deben caber en 150 KB.

## Accesibilidad
El título en nota de rescate lleva el texto real en `aria-label`. El texto de lectura (listas, letras) no rota y mantiene contraste AA.
