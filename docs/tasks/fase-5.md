# Fase 5 — Pedidos del usuario del 2026-09-30

Lista que el usuario envió tras probar la 0.2.3 en su PC y su teléfono. Orden acordado: primero documentar (este archivo), después **T5.0 Conectar** (el usuario lo aprobó: «la 1 dale») con su SQL entregado antes que nada, y luego T5.1–T5.15 en el orden de la lista. Las citas entre comillas son palabras del usuario.

Estado de Supabase al empezar la fase: el usuario ya ejecutó `01`–`04` (el 29-09 vio el error de RLS que arregla `05`). Debe ejecutar `05_arreglo_politicas.sql` (repetirlo no rompe nada) y el nuevo `06_conectar.sql`.

## T5.0 Conectar: controlar la reproducción entre PC y celular (como Spotify Connect)
«el sql para que se sincronice lo que estoy escuchando en el pc con lo que estoy escuchando en el celular».
- SQL `supabase/06_conectar.sql`: tablas `devices` (un dispositivo por instalación: nombre, tipo, estado de reproducción, última señal) y `device_commands` (órdenes de un dispositivo a otro de la misma cuenta), RLS «solo lo tuyo», y RPC `connect_sync` que en una sola llamada publica mi estado, recoge mis órdenes pendientes (y las borra) y devuelve mis otros dispositivos activos.
- Rust: id de dispositivo estable (en ajustes locales), bucle de sondeo adaptativo (rápido cuando hay otro dispositivo activo, lento si no), aplicar órdenes al reproductor (reproducir, pausar, siguiente, anterior, posición, volumen, poner una pista con su cola, transferir).
- Interfaz: selector de dispositivos en la barra del reproductor (PC) y en el reproductor del celular; aviso «Reproduciendo en <PC>» con controles remotos; «Reproducir aquí» (transferir con posición y cola).
- Criterio: desde el celular se pausa, se pasa canción y se cambia el volumen del PC y viceversa; al transferir, la canción sigue en el otro dispositivo en la misma posición y el primero se pausa.

## T5.1 Me gusta de Spotify: botón y carga completa
«agrega un botón para sincronizar los me gusta… y también en la parte de sincronización… aún no me trae mis 5000 de Spotify y demás playlists, se queda trabado».
- Botón «Sincronizar me gusta» en la vista Me gusta y en la vista Sincronizar.
- Investigar por qué la importación de los ~5.000 me gusta y de las playlists de Spotify se queda trabada (paginación, límites del puente web, emparejamiento) y arreglarlo; progreso visible.

## T5.2 Calidad de audio: más calidad sin tirones
«dijiste que con Opus sí había más calidad… busca otra… si no, agrega que si se quiere mayor calidad se va a cambiar (PC y Android), pero investiga cómo otros proyectos lo han optimizado para que no se trabe».
- Investigar cómo decodifican Opus otros reproductores (libopus vía `audiopus`/`opus` con FFI, Symphonia, decodificar en un hilo aparte con búfer grande) y medir.
- Si hay un decodificador Opus ≥ 20x tiempo real en esta máquina: ofrecer «Calidad alta (Opus 160 kbps)» en Ajustes, en PC y Android, sin tirones. Si no, la opción queda con aviso claro.

## T5.3 SQL de Conectar (entregado primero)
Cubierto por T5.0: el usuario pidió el SQL antes que todo lo demás.

## T5.4 Recomendaciones al final de las playlists
Como Spotify: al final de cada playlist, «Canciones recomendadas» basadas en la playlist, con botón para añadir cada una y botón para recargar otras.

## T5.5 Biblioteca de Android más compacta
Iconos y portadas un poco más pequeños en la biblioteca del celular, para ver más elementos a la vez.

## T5.6 Descubrimiento semanal de la plataforma principal
- Traer «Descubrimiento semanal» de la plataforma principal elegida (Spotify, YouTube Music o Sonora; ajuste para elegirla).
- Se actualiza sola cada lunes y tiene botón «Actualizar».

## T5.7 Mejor reproducción automática y recomendaciones propias
Mejorar la radio y la reproducción automática al acabar la cola: continuación de la radio (deuda registrada), mezcla de gustos del usuario (me gusta, escuchas, artistas seguidos), sin repetir y respetando lo que salta.

## T5.8 DJ de Sonora
«agrega el DJ de Spotify, creo que no se puede traer, entonces diseña tu propio DJ, que se le pueda hablar y pedir… y que también genere una imagen para compartir en redes».
- DJ propio: sesiones con presentación entre bloques (texto y, si es viable, voz local del sistema), elige música con el motor de recomendaciones.
- Se le puede escribir o hablar: «ponme algo más tranquilo», «rock de los 2000», «lo que escuchaba en junio»…
- Genera una imagen para compartir en redes (tarjeta con la sesión o la canción, como las de Wrapped).

## T5.9 Explorar según el gusto de la persona
«que salgan cosas lógicas de acuerdo al gusto de la persona y de acuerdo a su plataforma principal… yo no escucho reguetón y me sale solo reguetón».
- Explorar personalizado a partir de los gustos (géneros y artistas de la biblioteca y las escuchas) y de la plataforma principal; lo que no escucha, abajo o fuera.

## T5.10 Mixes y descubrimientos propios de Sonora
Sonora genera sus propios mixes: por género, por artista, por época o ánimo, y un «descubrimiento» propio con música nueva parecida a lo que escucha.

## T5.11 Portadas personalizadas de las playlists de Spotify
Las playlists importadas de Spotify no traen la imagen personalizada: traerla (y reflejarla en el espejo).

## T5.12 Buscar con cuadrícula de géneros
Al abrir Buscar no enfocar el cuadro de texto: mostrar primero la cuadrícula de géneros y categorías (como Spotify).

## T5.13 Artistas seguidos y novedades
Traer los artistas seguidos de Spotify y de YouTube Music a Sonora y avisar (notificaciones) cuando alguno publica algo nuevo.

## T5.14 «Añadir a Me gusta» con varias seleccionadas
Con Ctrl+A (seleccionar todas) y «Añadir a Me gusta», no se añaden. Arreglarlo para cualquier selección múltiple.

## T5.15 Corazón en el mini reproductor
Botón de me gusta en el mini reproductor (ventana flotante del PC y mini reproductor del celular).

## Pedidos añadidos el mismo día (mensaje posterior del usuario)

### T5.16 Auriculares Bluetooth en Android (importante)
«cuando conecto audífonos Bluetooth al celular, no reproduce la música, se traba». La salida AAudio queda atada al dispositivo anterior: reabrir la salida al cambiar la ruta de audio, reintentar mientras el Bluetooth termina de conectarse, y reanudar tras perder el foco un momento.

### T5.17 Canciones que se traban, se pausan solas y saltan
«en varias canciones, por ejemplo "Dimensions", se trababa, se pausaba y ponía… y de la nada pasaba a la siguiente canción», con las pestañas de Chrome caídas a la vez. Investigar en los registros y arreglar.

### T5.18 Cortes más suaves
«mejora los cortes de las opciones en el reproductor, un poco más suavizados»: pausar, reanudar, cambiar de canción y buscar con un fundido corto en vez de un corte seco.

### T5.19 Playlists duplicadas (encontrado al revisar T5.1)
207 copias de playlists de Spotify creadas el 29-09 por el fallo de RLS de la nube. Repararlas una vez y evitar que vuelvan.

## Pedidos del 2026-10-02 (tras probar la 0.2.4)

El DJ no aparecía porque se hizo después de la 0.2.4 (sale en la 0.2.5). Lista del usuario, con sus palabras entre comillas:

- **T5.20 Me gusta de Spotify completos y revisión manual (urgente).** «mis me gusta de Spotify sigue sin traerlos todos, y tampoco me deja, como en la sincronización normal, revisar cuáles no se sincronizaron para elegirlo manualmente».
- **T5.21 Espejo automático de todo (urgente).** «si yo le doy like a una canción en Sonora AUTOMÁTICAMENTE debe mandar eso para que en mi Spotify y en mi YouTube quede ese like, igual con las playlist y todo».
- **T5.22 Celular: la tarjeta «Me gusta» de la biblioteca tiene otro tamaño.**
- **T5.23 Botones que necesitan doble clic (urgente).** «la mayoría de botones me obligan a darle doble click para que funcionen».
- **T5.24 Origen dividido en el celular.** Con la cuenta de Sonora, el celular no separa lo que viene de Spotify, de YouTube Music y de Sonora (en el PC sí).
- **T5.25 Celular: hoja «Más» y efecto ovalado.** El efecto animado ovalado en la punta tapa y corta el texto de la primera opción (también en otros sitios). Inicio en el celular como Spotify: 2 filas de 2–3 playlists recientes por fila y debajo las secciones, en vez de playlists ocupando toda la pantalla.
- **T5.26 «Sonora» en vez de «Buenos días»** en el saludo de Inicio.
- **T5.27 Descubrimiento semanal elegible y por género.** Elegir si viene de YouTube Music o de Spotify; Spotify tiene el general y uno por género que cambia cada semana: replicarlo lo más fiel posible y que se actualice solo.
- **T5.28 Me gusta que se borra (urgente).** «a veces cuando le doy like a una canción no se guarda, se borra el like».
- **T5.29 Explorar más personalizado.** Un algoritmo con todo lo guardado para recomendar; que no salga reguetón a quien no lo escucha.
- **T5.30 Wrapped mucho más animado y dinámico**, inspirado en el de Spotify.
- **T5.31 Notificación y widgets con personalidad.** Un disco girando o una animación (pixel o normal, p. ej. un café) que muestre lo que suena.
- **T5.32 Esqueletos de carga** («fantasmas» de lo que va a aparecer) mientras algo carga.
- **T5.33 Pantalla de carga animada** con el logo de Sonora mientras carga lo principal.
- **T5.34 Conectar: dos dispositivos sonando a la vez (urgente).** Al poner música en el PC el celular siguió sonando; pausando el celular aparece lo del otro dispositivo, pero al tocar la barra se abre la canción local en vez de la remota.
- **T5.35 Pantalla «Reproduciendo ahora» como Spotify (urgente).** También se descuadra de tamaño en el celular, y falta un botón para añadir la canción a una playlist desde ahí. Al tocar la barra, la barra no debe seguir visible; mostrar letra y «A continuación» al bajar; «Ver portada» a veces se pone gigante y se rompe; portada por defecto y vídeo opcional.
- **T5.36 Enlaces sin subrayado y «A continuación» con imágenes.** Los textos que llevan a otras páginas no deben verse subrayados; en «Reproduciendo ahora», título, de dónde viene (playlist/álbum) y al bajar artista, letra, etc.; «A continuación» con portadas como Spotify.
- **T5.37 Otras apps de vídeo en el celular (urgente).** «cuando coloco otro video, digamos un reel en mi celular, la música no se pausa ni se baja el volumen, y cuando dejo de verlo el reproductor se traba y sigue como reproduciendo pero sin sonido».
- **T5.38 El vídeo se traba** al reproducirse en «Reproduciendo ahora».

## Pedidos del 2026-10-04

- **T5.39 Intro de Mamut.** Al abrir la app: fundido de entrada, se reproduce el vídeo de Mamut (`mamut-intro-horizontal-oscuro.mp4` en PC, `mamut-intro-vertical-oscuro.mp4` en el celular), fundido de salida lento, y después la pantalla de carga de Sonora, que espera a que carguen imágenes y todo lo necesario antes de abrir la app.
- **T5.40 Me gusta de Spotify por fin completos (urgente).** «Spotify sigue sin funcionar… tener una sincronización activa también evita que se guarden… entra en bucle la sincronización de los me gusta». Pedido: al pulsar «Sincronizar me gusta», una ventana que muestre las canciones cargándose una por una y vaya listando las que no funcionan (solo visual), en un ciclo hasta que no quede ninguna: deben pasar los casi 5.000. Hallazgos: la biblioteca tenía solo ~500 me gusta de Spotify aunque el emparejamiento ya resolvió ~18.000 canciones; el espejo no descansa (cada pasada recorre las 159 playlists, ~6 min, y la siguiente sale 15 s después).
- **T5.41 Las sincronizaciones nunca borran nada (CRÍTICO).** «prohíbe que pueda borrar playlists o borrar canciones cuando se hace la sincronización, eso NO PUEDE PASAR EN NINGÚN SENTIDO… solo puede agregar… me borró años de música». También: «dañó la portada de las playlists, en Spotify se ven re pixeladas».
  - Causa: `Cloud::select` no paginaba y Supabase corta en 1000 filas. La nube «veía» 1000 me gusta y la mezcla de tres vías tomó el resto (~3.500) por borrados: los quitó aquí y los marcó borrados en la nube; luego el espejo de Spotify, al no verlos aquí, los quitó de Spotify. Igual con las playlists de más de 1000 canciones (JCORE, «Mis megusta…», cortadas a 1000) y con canciones sin equivalente todavía. Las portadas se recomprimían a JPEG ≤256 KB al subirlas.
  - Arreglo: `select` pagina; todas las sincronizaciones (espejo de Spotify, nube, YouTube Music) son solo de añadir (`sonora_sync::mirror::add_only`); el proveedor de Spotify ya no tiene funciones para quitar canciones, borrar playlists, reordenar ni subir portadas y rechaza quitar de la biblioteca; YouTube Music solo recibe me gusta; ya no se borran playlists por «borradas en otro lado»; se quitó la reparación que borraba copias. Primera pasada tras actualizar: une ambos lados por completo (recupera lo cortado, p. ej. las 440 de JCORE que Spotify aún tenía).
  - Restauración: «Restaurar me gusta en Spotify» (Sincronizar y Ajustes) junta todos los me gusta que la cuenta de Sonora guardó alguna vez (la nube conserva las filas marcadas borradas), los de aquí, los de Spotify sin equivalente y, opcional, las canciones de Spotify emparejadas antes que no están en ninguna playlist; vuelve a darles me gusta en Spotify (solo lo que falte) y también aquí.
  - Copia de la base de datos en el momento del incidente: `backups/sonora-db-2026-10-04/`.

## Pedidos del 2026-10-11 (tras la 0.2.6)

- **T5.42 Búsqueda más lista.** «la última de Morat se llama "Me mata", pero si busco "me matas" no me aparece directamente». Comprobado: YouTube Music no la devuelve ni con «me matas» ni con «me mata» (solo con «me mata morat»). Arreglo: probar también la variante en singular/plural, usar los artistas que aparecen en los resultados y los que escucha el usuario para buscar «título + artista» por detrás y subir la canción que coincide (resultado principal si es de un artista que escucha). En la biblioteca local, la búsqueda ignora singular/plural.
- **T5.43 Cola de reproducción** con detalles feos en algunos temas.
- **T5.44 Deslizar con el dedo sobre una imagen** (celular) se ve feo.
- **T5.45 Tema estilo Spotify**, ligero (que siga optimizado).
- **T5.46 Playlists recientes = las escuchadas recientemente**, no las que la sincronización va cargando (Inicio las ordenaba por última modificación).
- **T5.47 Intro y carga en orden.** «se reproduce solamente el intro de Mamut de PC, así yo esté usando el celular. Y el cargando de Sonora aparece después de que ya apareció la principal… primero Mamut como marca de agua y después sí Sonora cargando hasta que todo esté full». Causas: la orientación se leía antes de que el WebView de Android tuviera tamaño (0 × 0 = horizontal); la pantalla de carga solo se montaba al acabar la intro, y su fundido de salida dejaba ver la app. Arreglo: el celular siempre usa el vídeo vertical; la pantalla de carga está debajo de la intro desde el principio y sus tiempos cuentan desde que la intro termina.

## Pedidos del 2026-10-15

- **T5.48 Sin sonido en audífonos Bluetooth (urgente).** «sigue sin sonar en audífonos… la música corre pero no suena en los audífonos» (Bluetooth). Causa: en Android cpal pedía a AAudio baja latencia (función `realtime`); con Bluetooth AAudio la niega y cpal lo avisa como error, y Sonora trataba cualquier error (también cada corte de búfer) como dispositivo perdido: reabría la salida en bucle y nunca sonaba, mientras la canción avanzaba. Arreglo: solo los errores de verdad reabren la salida; en Android sin baja latencia (la salida normal de música sigue sola al Bluetooth) y con el búfer que elige el sistema.

