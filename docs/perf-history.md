# Historial de rendimiento

Una línea por medición relevante (`pnpm perf`, mediana de 3 arranques tras uno de calentamiento). Anotar siempre la máquina: los tiempos dependen mucho del hardware y del disco.

**Máquinas**
- **M1**: portátil Intel Core i5-4300M (2 núcleos / 4 hilos, 2013), 11 GB RAM, Windows 10 22H2, WebView2 153. Repo, binario y perfil de WebView2 en **disco duro mecánico** (Toshiba MQ01ABD100, 5400 rpm); el sistema está en un SSD SATA. Windows Defender en tiempo real sin exclusiones.

| Fecha | Commit/tarea | Máquina | Arranque (ventana+WebView / interfaz) | RAM privada (suma WS) | CPU reposo | JS inicial gzip | Tema Neo gzip | Binario | Notas |
|---|---|---|---|---|---|---|---|---|---|
| 2026-09-24 | T0.7 | M1 | 2838 ms (2663 / 175) · runs 2602, 2838, 5283 | 76.3 MB (303.8 MB) | 0.05 % | 21.9 KB | 0.7 KB | 7.12 MB | Primera medición. Arranque por encima del techo (800 ms): casi todo es la creación de WebView2 desde el HDD; la interfaz tarda 175 ms. Flags de Chromium (`--disable-gpu`, `--renderer-process-limit=1`…) no cambian el arranque y ahorran ~10 MB. |
