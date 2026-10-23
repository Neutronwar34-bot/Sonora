# Auditoría completa (desde 2026-10-15)

Pedido del usuario: revisar todo, PC y Android, una y otra vez hasta que quede bien: bugs no encontrados, visuales feos o poco profesionales, cada función (si sirve, si es útil, si está bien puesta, si le falta algo para funcionar de verdad), orden de botones, cuentas conectadas, seguridad, reproducción, notificaciones, búsqueda. «re organiza si es necesario, crea más o quita si llega a ser necesario».

Estado: ✅ hecho · 🔧 en curso · ⏳ pendiente · 🔍 por revisar.

## Pedidos explícitos

- ✅ **Artista no clicable en la barra de reproducción.** Ahora cada artista enlaza a su página (o a su búsqueda si el catálogo no la conoce). Componente común `ArtistLinks` (barra y «Reproduciendo ahora»).
- ✅ **Clic derecho mostraba «Guardar / Inspeccionar» del navegador.** El menú del WebView se bloquea en toda la app (salvo campos de texto, para copiar y pegar); menús propios en la canción de la barra (menú de canción completo) y en las tarjetas (Reproducir / Abrir).
- ✅ **Notificación de nuevo lanzamiento no llevaba a nada.** Al anunciarlo, Sonora recuerda el álbum; al volver a la app en los 3 minutos siguientes (tocar la notificación la trae al frente en Windows y Android) abre el álbum. Si la app ya estaba delante, un aviso dentro de la app.
- ✅ **«120 no se cruzaron» sin poder revisarlos.** Botón «Revisar ahora» al final de la importación (la revisión se abre en la misma ventana), aviso con «Revisar» también en Me gusta, y cada canción busca sus candidatas sola al llegar a ella (sin pulsar «Buscar» una por una).
- 🔧 **El buscador a veces no encuentra por letra.** Hecho: la búsqueda local busca en las letras guardadas (3 palabras o más). YouTube Music ya encuentra las letras conocidas. LRCLIB no busca dentro de letras y Genius bloquea; sin una fuente libre de búsqueda por letra, queda así por ahora.
- 🔧 **Cuentas conectadas:** (hecho: Ajustes → Cuentas reorganizado en «Tu cuenta de Sonora», «Plataformas de música», «Escuchas», «Discord» y «Avanzado»; texto de Spotify corregido. Pendiente: probar cada conexión de punta a punta) revisar una por una (Spotify web, Spotify API, YouTube Music, YouTube API, Sonora/Supabase, Last.fm/ListenBrainz si existen).
- 🔧 **Seguridad.** Revisado:
  - Sin sitios que inyecten HTML (no hay `innerHTML`, `eval` ni `new Function`); Solid escapa todo el texto.
  - Ningún registro escribe tokens, cookies ni contraseñas; los tokens viven en el llavero del sistema.
  - Permisos de Tauri mínimos (`core:default`, arrastrar y cerrar ventana, `opener:default`); no hay enlaces externos que naveguen dentro de la ventana.
  - Las sincronizaciones nunca borran (T5.41) y la versión de desarrollo puede aislarse de las cuentas (`SONORA_ISOLATED`).
  - Pendiente: la ventana no tiene CSP (`csp: null`). Añadirla es recomendable, pero solo se puede probar en una compilación de lanzamiento, y esa usaría los datos y la instancia de la app instalada; queda para hacerlo con el usuario presente.
- 🔧 **Reproducción** (el usuario vio varios bugs sin documentar). Leídos los registros de la app instalada (solo lectura, 13–15 oct.): 70 fallos de stream, 55 recuperados y 15 saltos. Arreglado:
  - Respuesta vacía de YouTube («no suitable format reader») y cortes de red ya cuentan como recuperables (antes saltaban la canción).
  - Reintentos de 3 a 5, con pausa creciente (antes se agotaban todos los clientes en un segundo).
  - Vídeo retirado o no disponible: busca otra subida de la misma canción (comparador) y la reproduce; solo salta si no hay.
  - Descargas que fallaron todas a la vez con «no se encuentra el archivo» (32): si falta una carpeta o archivo, se vuelve a crear y la descarga se reintenta una vez.
  - El espejo ya no reintenta en cada pasada las playlists que Spotify lista pero no deja abrir (Blend borrados, privadas): esperan una semana.
- ⏳ **Visual en PC y Android:** distribución, orden de botones, estética.
- ⏳ **Recomendaciones** (Para ti, mixes, recomendaciones de playlist, autoplay): revisar calidad y utilidad.
- ✅ **DJ:** (voz en Android con el TextToSpeech del sistema; la música baja mientras habla) revisar y completar para que quede excelente (investigar el DJ de Spotify).
- ⏳ **Comparación con Spotify y YouTube Music en cada aspecto, por mínimo que sea**, para que la experiencia quede completa. «revisa y revisa y revisa todo, no solo lo que te nombro».

- ✅ **Conectar en tiempo real en el celular.** (Hecho: con el celular en reposo, la notificación y los widgets muestran lo que suena en el otro dispositivo, en tiempo real, y sus botones y el corazón lo controlan allí. Falta probarlo en el teléfono.) «no se comparte en tiempo real lo que estoy escuchando en el celular cuando estoy en el PC escuchando: en la notificación o en el widget me sale lo último que escuché en el celular, así en el PC esté sonando otra cosa». La notificación y el widget del celular deben mostrar (y controlar) lo que suena en el otro dispositivo cuando el celular no está reproduciendo.
- 🔧 **Tema Spotify 100 %.** (Hecho en PC: fuente Figtree, navegación con iconos, biblioteca con portadas y «Playlist · N canciones», botón verde redondo, acciones en gris, reloj en la duración, grises de Spotify en las barras, buscador en píldora, descripciones en gris, tarjeta del DJ. Pendiente: revisar móvil, pantalla «Reproduciendo ahora», menús.) «el modo Spotify es literalmente que se vea 100 % como Spotify, un tema completo, no solo color verde, sino toda la estética» (barra de reproducción, barra lateral «Tu biblioteca», cabeceras con degradado, botones, tipografía, tarjetas, móvil…).
- ⏳ **Reproductor completo como Spotify.** «un estudio y mejora automática de las funcionalidades básicas de un reproductor, que tenga todas las funcionalidades que tiene Spotify… que quede 100 % completo». Lista de funciones de Spotify contra Sonora, y completar lo que falte.
- ✅ **DJ con pedidos detallados y listas únicas.** (varios artistas, exclusiones, años, cantidad, solo nuevas, «más como esta», idioma; evita las últimas 400 canciones; azar ponderado; guardar como playlist) «no puedo pedirle cosas más detalladas, o que le genere playlists únicas siempre, sino que siempre genera las mismas». Entender pedidos compuestos (género + ánimo + época + artista + «sin X»…), variar cada sesión (no repetir lo de la vez anterior) y poder guardar la sesión como playlist.
- ✅ **Imágenes instantáneas.** (medido: cada portada nueva tardaba ~400 ms; ahora se precargan las de las 3 siguientes canciones en todos sus tamaños y al pasar de canción la portada cambia en ~40–60 ms; las portadas mantienen la anterior hasta tener la nueva y aparecen con un fundido suave) «cuando paso la canción se pone el título pero la imagen se demora, y cuando busco algo las imágenes se demoran en cargar». Precargar la portada de la siguiente canción, mostrar al instante la miniatura ya cargada mientras llega la grande, y precargar las imágenes de los resultados de búsqueda.
- ✅ **Jam y amigos.** (hecho: «Copiar código» de amigo; «Copiar invitación» del Jam con un enlace `sonora://jam/…` que lleva el código del anfitrión; campo «Unirme con un enlace o código» que, si aún no son amigos, envía la solicitud sola; arreglado el error 403 al unirse a un Jam: Sonora pedía la fila de vuelta y la regla de lectura de miembros lo rechazaba. Decidido: no se registra `sonora://` como enlace del sistema, porque WhatsApp y los navegadores no vuelven tocables los enlaces de esquema propio; haría falta una página web https intermedia (preguntar antes, ver plataformas). La invitación se pega en «Unirme con un enlace o código») «mejorar el Jam y el sistema de amigos, que se pueda copiar el código de amigo y mandar invitación por link del Jam».
- ⏳ **Entrega final.** Cuando todo esté revisado sin que se escape nada (y documentado aquí para no perder nada sin contexto): compilar el APK y el .exe.

- ✅ **Jam en tiempo real.** «no está transmitiendo lo que está escuchando la otra persona, me aparece como su última canción… si lo cierra y lo vuelve a abrir no funciona… si va por la mitad yo me uno y se pone desde el inicio… la cola si mi amigo la modifica a mí no se me modifica… si ella la pausa a mí no se me pausa». Causas: el Jam solo vivía en memoria, así que al cerrar y abrir la app (o actualizarla) nadie lo seguía transmitiendo; la cola no se compartía; al entrar la canción empezaba en 0; los relojes del PC y del celular difieren segundos. Arreglo: el Jam se recuerda y se retoma al abrir; se comparte la cola (30 siguientes) y se reemplaza en todos sin cortar la canción; se entra en el punto exacto (y en pausa si está en pausa); el tiempo se mide con el reloj del servidor (`updated_at`, desfase medido al unirse/escribir); los saltos de posición de cualquiera se comparten; sondeo barato (solo `updated_at`) y descarga del estado solo cuando cambia.
- ✅ **DJ: «algo nuevo» que ya tenías.** «el DJ me está recomendando como cosas que no conozco, cosas que ya tengo guardadas en mis me gusta o en playlist». Causa: «nuevo» solo miraba lo escuchado en Sonora (362 reproducciones), no las 5761 me gusta ni las playlists importadas. Arreglo: lo conocido = escuchado + me gusta + playlists propias, por id y por título+artista normalizados (otra subida del mismo tema también cuenta).
- ✅ **Estadísticas de Spotify para el DJ.** «¿se puede traer el tiempo de reproducción o estadísticas de Spotify y YouTube para que el DJ estudie mis patrones?». Spotify: con la sesión del reproductor web (sin Premium) se traen cada 24 h los artistas y canciones más escuchados del mes, 6 meses y siempre (`userTopContent`, el mismo dato del perfil de Spotify) y pesan en el gusto (DJ, mixes, «Para ti»); los artistas que no están en la biblioteca entran por nombre y el DJ los busca. Spotify no expone minutos escuchados. YouTube Music: la cuenta no está conectada; su historial requiere conectarla (pendiente si la conecta). En el celular el gusto de Spotify aún no viaja (solo el PC lo trae).
- ✅ **Voz del DJ más humana.** PC: Piper (TTS neuronal libre, MIT) con la voz `es_MX-claude-high` (Apache-2.0), descargadas la primera vez (≈85 MB, fijadas por SHA-256) y sin internet después; las frases se preparan al llegar la sesión (≈2 s cada una, la primera vez ≈15 s); si no está lista, habla la voz del sistema (eligiendo la de la región). Android: la voz instalada de mayor calidad para el idioma y la región del teléfono.
- ✅ **Buscar y ordenar dentro de una playlist** (como Spotify: «Buscar en la playlist», «Orden personalizado / Título / Artista / Álbum / Añadidas / Duración»).
- ✅ **Versión 0.3.0** (2026-10-16) con lo hecho hasta hoy; el APK con la intro vertical de Mamut (la detección del celular ahora es fija al compilar: `TAURI_ENV_PLATFORM`).

## Reproductor contra Spotify (estudio)

Ya tiene: aleatorio (separa canciones del mismo artista), repetir, transición entre canciones, sin cortes, normalización, ecualizador, velocidad, temporizador de apagado, miniplayer, letras sincronizadas, cola editable y con «borrar cola», radio de canción, Conectar, descargas sin conexión, Jam, compartir, atajos y teclas multimedia, historial, DJ, Wrapped.

Falta (orden de trabajo):
1. ✅ Sesión privada (no cuenta para historial, estadísticas, recomendaciones, Last.fm ni amigos).
2. ✅ «Ocultar canción» y «No me interesa este artista» (fuera de radio, DJ, mixes y recomendaciones).
3. ✅ Filtro de contenido explícito.
4. ✅ Créditos de la canción («Ver créditos» en el menú de cada canción).
5. ✅ Aleatorio inteligente como el de Spotify (el botón rota: apagado → aleatorio → inteligente; una recomendada cada 4, marcada con ✦ en la cola).
6. ✅ Recientes de Inicio solo con lo escuchado (playlists, álbumes, artistas, sesiones de DJ), sin rellenos.

## Hallazgos propios

- ✅ (0.3.1) Historial: canciones sin duración (reproducidas desde sitios sin ese dato); ahora se guarda la duración que da el stream al terminar.
- ✅ (0.3.0) Una regla de CSS del Historial alineaba a la derecha todas las barras de herramientas (14 pantallas).
- ⚠️ YouTube Music responde 403 tras varias búsquedas seguidas: la búsqueda inteligente (T5.42) hace hasta 3 consultas extra; vigilar y reducir si molesta.
- ✅ Bluetooth en Android sin sonido (T5.48, 0.2.8).
- ✅ La versión de desarrollo compartía cuenta con la del usuario (Conectar la veía como otro dispositivo y podía pausar su música). Modo aislado `SONORA_ISOLATED=1` (solo compilaciones de desarrollo): sin Conectar, nube, espejo ni sincronizaciones de cuentas.

## Registro

- 2026-10-23 · lote 5 (0.3.1): ventana «Añadir a playlist» como Spotify, buscador de playlists, filtro «encaja contigo» (escrituras/géneros + Last.fm), memoria de sesión, velocidad en la barra, deslizar en Android, inicio por plataforma (Sonora/YTM/Spotify), secciones del inicio de Spotify, YouTube en la TV (código de TV), unir playlists repetidas, Amigos rediseñado, letras sincronizadas primero, fragmento de 20 s en revisiones, pantalla de carga con %, sin intro de Mamut, actualizador desde GitHub (PC con firma, Android con instalador). Proyecto movido a D:\Repositorios\sonora (GitHub).

- 2026-10-16 · lote 4 (0.3.0): Jam en tiempo real, DJ con gustos de Spotify y voz natural, buscar/ordenar en playlists, barras de herramientas alineadas, intro vertical fija en el APK.

- 2026-10-16 · lote 3: permisos aprobados por el usuario en `.claude/settings.local.json` (sin `git push`); Conectar en la notificación/widgets del celular; tema Verde fiel a Spotify.
- 2026-10-15 · lote 2: DJ — frases variadas según la canción (nueva, antigua con su año, mismo artista, de las tuyas), baja la música mientras habla, sesión sin fin (añade la siguiente antes de acabar), «Cambiar el rollo», lista «En esta sesión», la cola dice «DJ · …», tarjeta del DJ en Inicio.
- 2026-10-15 · lote 1: artista clicable, menús de clic derecho, notificación de lanzamiento, revisión de me gusta sin equivalente, búsqueda en letras guardadas.
