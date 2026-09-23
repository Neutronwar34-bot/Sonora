# Cómo trabajar en este proyecto

## Ciclo de cada tarea
1. **Leer:** la tarea en su archivo de fase, la spec o specs que referencia y, si es un tema, su ficha.
2. **Planificar:** si la tarea es grande, dividirla en subpasos y anotarlos en `PROGRESS.md` bajo la tarea.
3. **Implementar** siguiendo `02-stack-y-convenciones.md`.
4. **Probar:** tests unitarios y de integración de lo nuevo. Ejecutar:
   - `cargo test --workspace`
   - `cargo clippy --workspace -- -D warnings`
   - `pnpm test` y `pnpm lint`
   - `pnpm perf` si la tarea toca arranque, reproducción, listas, temas o dependencias.
5. **Verificar los criterios de aceptación** uno por uno. Si la tarea tiene interfaz, arrancar la app y comprobarlo (con capturas si el entorno lo permite).
6. **Commit** con Conventional Commits.
7. **Actualizar `docs/PROGRESS.md`:** marcar `[x]`, fecha, nota de una línea (qué se hizo, decisiones, deudas).

## Reglas de avance
- Orden estricto dentro de una fase, salvo tareas marcadas como "paralelizable".
- No empezar la fase siguiente hasta completar la **tarea de cierre** de la actual (auditoría de rendimiento y revisión).
- Si una tarea queda bloqueada por algo externo (credenciales, decisión del usuario), marcarla `[!]` con el motivo y continuar con la siguiente que no dependa de ella.
- Si al implementar descubres que una spec está mal o incompleta, corrige la spec en el mismo commit y explica el cambio en la nota de PROGRESS.
- Deuda técnica consciente: anotarla en la sección "Deuda" de `PROGRESS.md`, nunca dejar `TODO` sin registrar.

## Cuando algo externo falla
- YouTube/Innertube: revisar el código actual de yt-dlp y ytmusicapi (ver `CLAUDE.md`), actualizar `resources/innertube-clients.json` o el parser, añadir un fixture nuevo que reproduzca el caso.
- Una crate o paquete no compila o cambió su API: revisar su documentación y changelog vigentes antes de buscar alternativas. Si hay que cambiar de dependencia, actualizar `02-stack-y-convenciones.md`.

## Contexto largo
Las sesiones pueden cortarse. Por eso:
- Commits pequeños y frecuentes; el repo siempre compila.
- `PROGRESS.md` siempre refleja el estado real.
- Al empezar una sesión nueva: leer `CLAUDE.md`, este archivo, `PROGRESS.md` y la tarea en curso. No releer todas las specs; solo las de la tarea.
