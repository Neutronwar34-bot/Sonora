# 10 · Aurora

**Esqueleto:** `classic` · **Esquema:** oscuro · **Fase:** F3 · `wantsPalette: true` · `effects: "heavy"`

## Concepto
Vidrio esmerilado flotando sobre una aurora que nace de la portada que suena. Colores que se mueven despacio, superficies translúcidas y esquinas amplias. El tema más atmosférico, construido con cuidado para que no sea el más lento.

## Tipografía
- **Plus Jakarta Sans** 400/500/700.
- Títulos de 32–64 px, interletraje −0.01em.

## Paleta
- Base: `--bg` `#0A0C14`, `--fg` `#F5F7FF`, `--fg-muted` `rgba(245,247,255,.62)`.
- Acento y colores de la aurora: los 3–5 colores de la paleta de la portada actual (`sonora://art/palette/`), ajustados en saturación y luminosidad para sobre fondo oscuro.
- Paneles: `rgba(255,255,255,.08)` con borde `rgba(255,255,255,.14)`.

## Capas de fondo
1. La portada actual pre-desenfocada (`sonora://art/blur/`, 64 px) escalada a pantalla completa al 115%, oscurecida al 55%.
2. Dos o tres "manchas" de aurora: imágenes pre-renderizadas de gradiente radial desenfocado en los colores de la paleta (generadas en Rust, 128 px), movidas muy lentamente con `transform` en bucles de 30–45 s desfasados.
3. Al cambiar de pista: la capa nueva entra por opacidad en 800 ms sobre la anterior, que luego se descarta.

## Vidrio
- `backdrop-filter: blur(24px) saturate(1.4)` **solo** en tres superficies: barra lateral, barra de reproducción y un panel flotante activo (menú, cola o letras). Nunca en tarjetas ni filas.
- Radios de 20 px en paneles, 14 px en tarjetas, 999 en botones.
- **Efectos reducidos** (opción, y automático si se detecta batería baja o GPU lenta): sin `backdrop-filter`, paneles `rgba(10,12,20,.78)` sólidos, fondo estático (sin manchas animadas). Debe verse bien también así.

## Componentes clave
- **PlayButton:** círculo de vidrio de 56 px con brillo en el borde superior y triángulo blanco.
- **ProgressBar:** línea de 4 px con la parte reproducida en gradiente de los dos colores principales de la paleta.
- **NowPlaying:** portada grande con reflejo suave en el suelo (una copia invertida con máscara de opacidad), letras debajo en vidrio.
- **Tarjetas:** sin vidrio; fondo `rgba(255,255,255,.05)` que sube a `.09` al pasar el ratón.

## Movimiento
`subtle` en la interfaz (160–240 ms). El único movimiento continuo es la aurora.

## Detalle memorable
La aurora que cambia con cada canción, como si la música tiñera el cielo.

## Rendimiento (obligatorio medir)
- CPU en reposo con efectos completos ≤ 3%; si no se cumple en la máquina de pruebas, reducir el número de manchas o su tamaño antes que el presupuesto.
- Manchas y fondos siempre como imágenes pequeñas escaladas; jamás `filter: blur()` en vivo.
- Pausar la aurora con la ventana oculta o sin foco durante más de 60 s.
