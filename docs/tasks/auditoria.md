# Auditoría completa (desde 2026-10-15)

Pedido del usuario: revisar todo, PC y Android, una y otra vez hasta que quede bien: bugs no encontrados, visuales feos o poco profesionales, cada función (si sirve, si es útil, si está bien puesta, si le falta algo para funcionar de verdad), orden de botones, cuentas conectadas, seguridad, reproducción, notificaciones, búsqueda. «re organiza si es necesario, crea más o quita si llega a ser necesario».

Estado: ✅ hecho · 🔧 en curso · ⏳ pendiente · 🔍 por revisar.

## Pedidos explícitos

- ✅ **Artista no clicable en la barra de reproducción.** Ahora cada artista enlaza a su página (o a su búsqueda si el catálogo no la conoce). Componente común `ArtistLinks` (barra y «Reproduciendo ahora»).
- ✅ **Clic derecho mostraba «Guardar / Inspeccionar» del navegador.** El menú del WebView se bloquea en toda la app (salvo campos de texto, para copiar y pegar); menús propios en la canción de la barra (menú de canción completo) y en las tarjetas (Reproducir / Abrir).
- ✅ **Notificación de nuevo lanzamiento no llevaba a nada.** Al anunciarlo, Sonora recuerda el álbum; al volver a la app en los 3 minutos siguientes (tocar la notificación la trae al frente en Windows y Android) abre el álbum. Si la app ya estaba delante, un aviso dentro de la app.
- ✅ **«120 no se cruzaron» sin poder revisarlos.** Botón «Revisar ahora» al final de la importación (la revisión se abre en la misma ventana), aviso con «Revisar» también en Me gusta, y cada canción busca sus candidatas sola al llegar a ella (sin pulsar «Buscar» una por una).
- 🔧 **El buscador a veces no encuentra por letra.** Hecho: la búsqueda local busca en las letras guardadas (3 palabras o más). YouTube Music ya encuentra las letras conocidas. LRCLIB no busca dentro de letras y Genius bloquea; sin una fuente libre de búsqueda por letra, queda así por ahora.
- ⏳ **Cuentas conectadas:** revisar una por una (Spotify web, Spotify API, YouTube Music, YouTube API, Sonora/Supabase, Last.fm/ListenBrainz si existen).
- ⏳ **Seguridad.**
- ⏳ **Reproducción** (el usuario vio varios bugs sin documentar).
- ⏳ **Visual en PC y Android:** distribución, orden de botones, estética.
- ⏳ **Recomendaciones** (Para ti, mixes, recomendaciones de playlist, autoplay): revisar calidad y utilidad.
- ⏳ **DJ:** revisar y completar para que quede excelente (investigar el DJ de Spotify).
- ⏳ **Comparación con Spotify y YouTube Music en cada aspecto, por mínimo que sea**, para que la experiencia quede completa. «revisa y revisa y revisa todo, no solo lo que te nombro».

## Hallazgos propios

- ⚠️ YouTube Music responde 403 tras varias búsquedas seguidas: la búsqueda inteligente (T5.42) hace hasta 3 consultas extra; vigilar y reducir si molesta.
- ✅ Bluetooth en Android sin sonido (T5.48, 0.2.8).

## Registro

- 2026-10-15 · lote 1: artista clicable, menús de clic derecho, notificación de lanzamiento, revisión de me gusta sin equivalente, búsqueda en letras guardadas.
