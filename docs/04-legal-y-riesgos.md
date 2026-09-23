# Legal y riesgos

## Términos de servicio
- Usar la API interna de YouTube Music, extraer streams y descargar audio va contra los términos de servicio de YouTube. El proyecto es para uso personal.
- No se publica en tiendas, no se monetiza, no se distribuye como servicio.
- La app muestra un aviso breve en el primer arranque.

## Cuentas
- Las funciones con sesión (feed personalizado, biblioteca de YouTube Music, sincronización por API interna) usan cookies de la cuenta del usuario. Google podría restringir cuentas que detecte como automatizadas. La interfaz recomienda una cuenta secundaria y limita el ritmo de peticiones.
- La API oficial de YouTube Data v3 y la Web API de Spotify se usan con credenciales que el propio usuario registra.

## Dependencias de terceros
- `yt-dlp`: licencia Unlicense. Se descarga desde sus releases oficiales de GitHub.
- `ffmpeg`: se descarga una build estática oficial solo si el usuario elige un formato que lo requiera. Se indica la licencia (LGPL/GPL según la build) en `THIRD_PARTY.md`.
- `ytmusicapi`: MIT. Si se porta lógica de sus parsers, se da crédito en `THIRD_PARTY.md`.
- Fuentes: solo licencias OFL o equivalentes libres, vía `@fontsource`. No usar fuentes extraídas de sistemas operativos (por ejemplo, las de Windows 95).
- Ilustraciones de temas (busto de Vaporwave, texturas del zine, madera de Hi-Fi): originales, generadas con SVG/CSS o de dominio público.

## Riesgos técnicos
| Riesgo | Mitigación |
|---|---|
| YouTube cambia Innertube y deja de funcionar la resolución | yt-dlp como respaldo automático; clientes en JSON actualizable; aviso en la interfaz si ambos fallan |
| yt-dlp queda desactualizado | comprobación de versión semanal y actualización automática |
| Cambios en el formato de respuesta de búsqueda/navegación | parsers defensivos, fixtures, test de humo diario opcional (`scripts/smoke-ytm`) |
| Spotify restringe más su API | el diseño solo depende de buscar, leer y crear playlists |
| Cuota de YouTube Data API (10 000 unidades/día) | modo interno sin cuota como alternativa; trabajos reanudables al día siguiente |
