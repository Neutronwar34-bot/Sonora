# Spec: motor de temas

## Objetivo
Permitir 10 (y más) temas con estéticas radicalmente distintas —estructura, tipografía, formas, texturas, iconos, animaciones y componentes— sin duplicar lógica y sin coste de rendimiento para los temas inactivos.

## Concepto: esqueleto + piel
- **Esqueleto (shell):** layout global. Hay 4 en `src/shells/`:
  - `classic`: barra lateral izquierda, contenido en el centro, barra de reproducción abajo, panel derecho opcional (cola/letras). Variantes por parámetro: `reduced` (Ma) y `text` (Terminal).
  - `console`: la app como un equipo de hardware. Un "chasis" central con el reproductor como protagonista (tocadiscos/display/perillas) y la navegación en pantallas o cajones del equipo.
  - `editorial`: composición tipo póster o revista en cuadrícula. La navegación es un índice tipográfico; el reproductor es una franja o bloque integrado en la composición.
  - `windows`: escritorio con ventanas movibles, redimensionables y minimizables (biblioteca, reproductor, cola, letras, EQ), barra de tareas y menú de inicio. Las posiciones de las ventanas se recuerdan por tema.
- **Piel (skin):** tokens, CSS y componentes propios del tema.

## Estructura de un tema

```
src/themes/brutal/
├── manifest.ts        # metadatos y configuración
├── tokens.css         # variables CSS bajo [data-theme="brutal"]
├── skin.css           # estilos de componentes base por data-ui
├── components/        # sustituciones de slots (opcional)
│   ├── PlayButton.tsx
│   ├── TrackRow.tsx
│   └── ...
├── assets/            # SVG, texturas pequeñas (optimizadas)
└── preview.png        # miniatura para el selector (≤ 30 KB)
```

```ts
// manifest.ts
export default {
  id: "brutal",
  name: { es: "Brutal", en: "Brutal" },
  shell: "editorial",
  shellOptions: {},
  colorScheme: "light",           // light | dark | both (si soporta ambos, usa prefers-color-scheme o ajuste)
  fonts: () => import("./fonts"),  // importa @fontsource solo de este tema
  rowHeight: 56,                   // alto de fila en listas (px)
  motion: "snappy",                // none | subtle | snappy | playful | slow
  effects: "none",                 // none | light | heavy (heavy → ofrece "efectos reducidos")
  wantsLevels: false,              // si el tema pide niveles de audio (VU, visualizadores)
  wantsPalette: false,             // si usa colores extraídos de la portada
  components: () => import("./components"), // mapa de slots sustituidos
  voice: null,                     // opcional: sobrescrituras de textos i18n con la voz del tema
} satisfies ThemeManifest;
```

## Slots
Las vistas y shells no pintan componentes concretos: piden slots al registro. Si el tema activo no sustituye un slot, se usa el componente base.

Lista de slots (mínimo):
`AppFrame`, `NavItem`, `PlaylistNavItem`, `SearchBox`, `PlayButton`, `TransportControls`, `ProgressBar`, `VolumeControl`, `LikeButton`, `ShuffleButton`, `RepeatButton`, `TrackRow`, `TrackListHeader`, `CoverArt`, `AlbumCard`, `ArtistCard`, `PlaylistCard`, `ShelfRow`, `PageHeader` (cabeceras de artista/álbum/playlist), `NowPlaying`, `MiniPlayer`, `LyricsView`, `QueuePanel`, `ContextMenu`, `Dialog`, `Toast`, `Tabs`, `Toggle`, `Slider`, `Button`, `Input`, `EmptyState`, `Loading`, `EqualizerPanel`, `WrappedCard`.

Cada slot tiene un contrato de props en `src/themes/contracts.ts`. Los componentes de tema reciben datos y callbacks de los hooks; nunca llaman IPC ni guardan estado de dominio.

## Tokens base obligatorios
Todo tema define al menos:
```
--bg, --bg-elevated, --bg-sunken, --fg, --fg-muted, --fg-subtle,
--accent, --accent-fg, --danger, --success, --border, --focus-ring,
--font-display, --font-body, --font-mono,
--radius-sm, --radius-md, --radius-lg,
--space-unit, --row-height, --duration-fast, --duration-base, --easing
```
Los componentes base solo usan tokens, así que un tema que solo defina tokens ya es funcional (aunque los 10 temas del plan van mucho más allá).

## Carga y cambio de tema
1. El tema activo se guarda en ajustes y en `localStorage` (para aplicarlo antes del primer paint sin esperar a la base de datos).
2. `index.html` incluye un script mínimo en línea que pone `data-theme` en `<html>` desde `localStorage`.
3. El registro hace `import()` del tema (tokens, skin, fuentes, componentes) y cambia el shell si es distinto.
4. Al cambiar de tema: cargar el nuevo, aplicar en una sola actualización (con `document.startViewTransition` si está disponible, respetando `prefers-reduced-motion`), y desmontar el anterior. Los CSS de temas inactivos se eliminan del DOM.
5. Presupuesto: < 250 ms (ver `03-rendimiento.md`).

## Selector de temas
En ajustes → Apariencia: cuadrícula con la miniatura de cada tema, nombre y una frase. Al pasar el ratón o enfocar, vista previa en vivo en un recuadro (un shell reducido con datos reales). Botón aplicar. Opciones por tema cuando las haya (variante de color, efectos reducidos).

## SDK para temas nuevos
`docs/themes/README.md` explica cómo crear un tema: copiar `src/themes/_template/`, editar el manifiesto, tokens y skin, sustituir los slots necesarios y registrarlo en `registry.ts`. Un test automático verifica que cada tema registrado: define todos los tokens base, sus slots cumplen los contratos, y su bundle respeta el presupuesto de tamaño.
