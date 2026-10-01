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
