# 06 · Hi-Fi

**Esqueleto:** `console` · **Esquema:** oscuro (materiales) · **Fase:** F2 · `wantsLevels: true`

## Concepto
Un equipo de alta fidelidad de los años 70: frontal de aluminio cepillado, laterales de nogal, tocadiscos, vúmetros de aguja con luz ámbar y perillas que se giran. Skeuomorfismo sin vergüenza: todo parece que se puede tocar.

## Tipografía
- Display de segmentos: **DSEG7 Classic** (paquete npm `dseg`, OFL) para tiempo, número de pista y volumen.
- Rótulos del panel: **Barlow Condensed** 500, pequeños, espaciados, serigrafiados en blanco hueso sobre aluminio.
- Listas en el cajón: **Barlow Condensed** 400 a 15 px.

## Paleta y materiales
| Elemento | Valor |
|---|---|
| Aluminio | base `#B9BCBF` con líneas de cepillado (`repeating-linear-gradient` de 1 px, variaciones ±4% de luminosidad) y un brillo radial muy suave |
| Nogal | `#4A2C1A` a `#6B3F22` con veta generada por una textura SVG pequeña (`feTurbulence` renderizado **una vez** a PNG en build o en Rust, nunca en vivo) |
| Vidrio del display | `#0C0B09` |
| Segmentos y luz | `#FFB23F` (ámbar), segmentos apagados al 8% |
| Serigrafía | `#EFE8DA` |
| Plástico de botones | `#1B1B1B` con bisel superior claro |

## Layout (esqueleto console)
```
┌──────────────────────────────────────────────────────────────┐
│▓│  ┌───────────────┐   ┌─────────────────────┐  ◉ VOL   ◉ BAL│▓│
│▓│  │  tocadiscos   │   │ 02:31  │  PISTA 04  │               │▓│
│▓│  │  (portada =   │   │ título — artista    │  ◉ BAJOS ◉ AGU│▓│
│▓│  │   etiqueta)   │   ├──────────┬──────────┤               │▓│
│▓│  │       ╲brazo  │   │ VU  L    │ VU  R    │               │▓│
│▓│  └───────────────┘   └──────────┴──────────┘               │▓│
│▓│  [ ◀◀ ][ ▶ ][ ■ ][ ▶▶ ]  [ALEAT][REPET]  [BIBLIOTECA ▼]     │▓│
├──────────────────────────────────────────────────────────────┤
│  cajón deslizable: navegación, búsqueda y listas              │
└──────────────────────────────────────────────────────────────┘
```
El cajón inferior contiene todas las vistas (inicio, búsqueda, biblioteca...) en un panel oscuro. Se puede subir para ocupar casi toda la ventana, dejando visible la franja del display y el transporte.

## Componentes clave
- **Tocadiscos:** plato SVG con surcos (círculos concéntricos finos); la portada es la etiqueta central. Gira a 33⅓ rpm (1,8 s por vuelta) con `transform: rotate` en CSS; se detiene con `animation-play-state: paused` al pausar. El **brazo** rota de 0° (reposo) a 20–28° según el progreso de la pista, actualizado cada segundo con `transition`.
- **Vúmetros:** caja con escala impresa (−20 a +3 VU), aguja que rota según el nivel. Balística en JS: integración de ~300 ms (subida y bajada) aplicada a los niveles del motor; solo se actualiza `transform`.
- **Perillas:** arrastre vertical para girar (y rueda del ratón); flechas del teclado ±1 paso. Volumen, balance y en el panel EQ las 10 bandas como perillas pequeñas.
- **Transporte:** teclas de piano mecánicas; al pulsar se hunden 2 px con sombra interior; la tecla de play queda enclavada mientras suena.
- **Display:** tiempo y número de pista en segmentos; título y artista en texto matricial ámbar desplazándose si no caben (marquesina con `transform`, pausa en los extremos).
- **Listas del cajón:** filas como etiquetas de casete — fondo crema, texto a máquina en Barlow Condensed, una línea de color por playlist.
- **Mini reproductor:** una pletina de casete con los dos carretes girando.

## Movimiento
Físico: aceleraciones y deceleraciones como un motor (el plato tarda 600 ms en alcanzar la velocidad y en detenerse).

## Detalle memorable
**Bajar la aguja:** al empezar una pista, el brazo se mueve desde el reposo hasta el borde del disco en 700 ms antes de que el plato alcance velocidad. Solo visual: el audio empieza sin esperar.

## Rendimiento
- Las texturas (veta, cepillado) son imágenes estáticas o gradientes; ninguna se recalcula.
- Solo tres cosas se animan: rotación del plato, brazo y agujas. Todo con `transform`.
- Con la ventana oculta: plato detenido y niveles desuscritos.

## Accesibilidad
Las perillas son `role="slider"` con `aria-valuenow`; las teclas de piano son botones reales con etiqueta.
