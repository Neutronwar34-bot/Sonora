# Temas

Cada ficha describe un tema con suficiente detalle para implementarlo sin inventar la estética. Antes de implementar un tema, lee `docs/specs/theme-engine.md`.

| # | Id | Nombre | Esqueleto | Fase |
|---|---|---|---|---|
| 01 | `neo` | Neo | classic | F1 |
| 02 | `brutal` | Brutal | editorial | F1 |
| 03 | `punk` | Punk Zine | editorial | F2 |
| 04 | `ma` | Ma | classic (reduced) | F2 |
| 05 | `terminal` | Terminal | classic (text) | F2 |
| 06 | `hifi` | Hi-Fi | console | F2 |
| 07 | `swiss` | Suizo | editorial | F2 |
| 08 | `win95` | Win95 | windows (chrome: classic) | F3 |
| 09 | `vapor` | Vaporwave | windows (chrome: floating) | F3 |
| 10 | `aurora` | Aurora | classic | F3 |
| 11 | `verde` | Verde (estilo Spotify) | classic | F5 |

## Reglas para todos los temas
1. **Funcionalidad completa.** Todas las vistas, menús, diálogos y atajos funcionan en todos los temas.
2. **La estética se apuesta en un lugar.** Cada ficha tiene un "detalle memorable". Ese es el momento de lucirse; el resto del tema es disciplinado y coherente.
3. **Rendimiento.** Presupuestos de `docs/03-rendimiento.md`. Animaciones solo con `transform`/`opacity`, pausadas con la ventana oculta. Texturas ≤ 20 KB cada una. Nada de filtros CSS costosos en áreas grandes.
4. **Accesibilidad.** Foco visible, teclado completo, `prefers-reduced-motion`, contraste AA en texto de lectura y controles.
5. **Originalidad.** Ilustraciones, iconos y texturas propios (SVG/CSS) o de dominio público. Nada copiado de productos reales (ni iconos de Windows, ni logos, ni skins de Winamp).
6. **Fuentes.** Solo `@fontsource` con licencia OFL, subconjunto latino, cargadas solo por su tema. Si una fuente propuesta no está disponible en fontsource, elegir la alternativa libre más cercana y anotarlo en la ficha.
7. **Verificación visual.** Al terminar un tema, hacer capturas de: inicio, búsqueda, álbum, playlist larga, ahora suena, letras, ajustes, menú contextual y reproductor mini. Guardarlas en `docs/themes/screenshots/<id>/` y revisarlas contra la ficha antes de marcar la tarea.

## Crear un tema nuevo
1. Copiar `src/themes/_template/` a `src/themes/<id>/`.
2. Editar `manifest.ts`, `tokens.css` y `skin.css`.
3. Sustituir los slots necesarios en `components/`.
4. Registrar en `src/themes/registry.ts`.
5. Ejecutar `pnpm test themes` (valida tokens, contratos y tamaño).
6. Escribir su ficha en `docs/themes/NN-<id>.md` siguiendo el formato de las existentes.
