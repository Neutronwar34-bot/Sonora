# Historial de rendimiento

Una línea por medición relevante (`pnpm perf`, mediana de 3 arranques tras uno de calentamiento). Anotar siempre la máquina: los tiempos dependen mucho del hardware y del disco.

**Máquinas**
- **M1**: portátil Intel Core i5-4300M (2 núcleos / 4 hilos, 2013), 11 GB RAM, Windows 10 22H2, WebView2 153. Repo, binario y perfil de WebView2 en **disco duro mecánico** (Toshiba MQ01ABD100, 5400 rpm); el sistema está en un SSD SATA. Windows Defender en tiempo real sin exclusiones.

| Fecha | Commit/tarea | Máquina | Arranque (ventana+WebView / interfaz) | RAM privada (suma WS) | CPU reposo | JS inicial gzip | Tema Neo gzip | Binario | Notas |
|---|---|---|---|---|---|---|---|---|---|
| 2026-09-24 | T0.7 | M1 | 2838 ms (2663 / 175) · runs 2602, 2838, 5283 | 76.3 MB (303.8 MB) | 0.05 % | 21.9 KB | 0.7 KB | 7.12 MB | Primera medición. Arranque por encima del techo (800 ms): casi todo es la creación de WebView2 desde el HDD; la interfaz tarda 175 ms. Flags de Chromium (`--disable-gpu`, `--renderer-process-limit=1`…) no cambian el arranque y ahorran ~10 MB. |
| 2026-09-26 | T1.14 (fin de fase 1) | M1 | Neo 1551 ms (1375 / 176) · runs 1323, 1551, 3101 · Brutal 2157 ms (1963 / 194) · runs 1995, 2157, 2387 | Neo 92.3 MB (342.8) · Brutal 91.5 MB (325.0) | 0 % | 44.9 KB | Neo 1.7 KB + fuentes 73.3 KB · Brutal 4.4 KB + fuentes 117.6 KB | 17.03 MB | Biblioteca sembrada de 10 000 pistas, 12 playlists (la mayor de 2 000), 300 escuchas (`examples/seed.rs`). La interfaz sigue en presupuesto (≤ 200 ms); el arranque total sigue dominado por WebView2 desde el HDD (ver Bloqueos). Benchmarks de biblioteca: FTS 2,4 ms, rango de 100 filas 0,6–0,8 ms, mover ítem 0,1 ms. Siguiente precargada 16 ms (T1.5). Cambio de tema 73–219 ms (dev). Corregido `perf.mjs`: contaba las fuentes como JS+CSS del tema. |
