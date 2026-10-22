# Pendientes

Lo que falta por hacer en Sonora. Se tacha (✅) al terminar y se dice en qué
versión salió. El detalle técnico de cada arreglo está en
[docs/tasks/auditoria.md](docs/tasks/auditoria.md).

Estado: ⏳ pendiente · 🔧 en curso · ✅ hecho · ❓ hay que decidir algo.

## Pedidos del 22-10

1. 🔧 **Velocidad de reproducción:** al cambiarla, la duración de la canción y
   la barra de progreso dejan de mostrarse. *Hecho (0.3.1): la barra avanzaba
   a 1× entre actualizaciones (saltos a otras velocidades) y ahora sigue la
   velocidad; junto a la barra se ve «1,25×» (un clic vuelve a 1×). En el PC
   no se pudo reproducir que desaparezcan: falta saber si pasa en el
   celular.*
2. ✅ **Añadir canciones a playlists:** da error, y arrastrar no funciona ni en
   el celular ni en el PC. Hacerlo como Spotify. *(0.3.1) El menú listaba las
   552 playlists sin poder desplazarse e incluía los mixes generados (de ahí
   el error). Ahora es una ventana como la de Spotify: buscador, «Nueva
   playlist», lista que se desplaza con portadas y marca ✓ donde ya está.*
3. ✅ **Mixes y recomendaciones en aleatorio:** que no se repitan canciones que
   ya sonaron en la misma sesión; y sobre todo, que no recomiende cosas que
   no tienen nada que ver (música india tras electrónica/metal/k-pop).
   *(0.3.1) Memoria de la sesión (por canción, no solo por video) en el
   aleatorio inteligente y la reproducción automática; en aleatorio una lista
   con la misma canción repetida la pone una vez. Filtro «encaja contigo»
   en reproducción automática, aleatorio inteligente y DJ: fuera idiomas y
   escrituras que casi no escuchas y artistas de géneros que no escuchas.*
4. ⏳ **Pantalla principal:** poder cambiar entre Sonora, YouTube Music,
   Spotify o varias a la vez. Cada opción solo aparece si esa cuenta está
   conectada.
5. ⏳ **Discord:** volver a explicar cómo se añade Sonora como app en Discord.
6. ✅ **Biblioteca:** botón de búsqueda para encontrar playlists por nombre.
   *(0.3.1) Buscador y orden (personalizado, modificadas recientemente,
   alfabético) en la pestaña Playlists.*
7. ✅ **Pantalla principal:** mostrar primero en las opciones deslizables el Descubrimiento semanal y las
   recomendaciones. *(0.3.1) «Tus mixes» empieza con Descubrimiento semanal
   (y el de tu género), Radar de novedades y el DJ; las recomendaciones
   («Porque escuchas…») van justo después, antes de lo escuchado.*
8. ⏳ **Amigos:** mejorar la estructura y la estética.
9. ⏳ **Secciones de Spotify:** ver si se pueden traer las secciones de
   descubrimiento de Spotify tal como Spotify las divide.
10. ⏳ **Canciones que no cruzaron:** poder escuchar un fragmento de cada una
    para decidir.
11. 🔧 **Android, pantalla principal:** no se puede deslizar libremente; si el
    dedo empieza sobre la portada de una playlist, no se mueve. *(0.3.1)
    Causa: las filas deslizables bloqueaban también el gesto vertical. Falta
    probarlo en el celular.*
12. ⏳ **Letra:** poder ajustar la sincronización entre la letra y la música.

## Hallazgos nuevos

- ⏳ **Actualizador automático desde GitHub:** la app busca la versión nueva
  en las releases de GitHub, la descarga sola y solo pide permiso para
  instalar (PC y Android).
- ⏳ **Proyecto en GitHub:** pasar el proyecto a `D:\Repositorios\sonora`
  (repositorio `Neutronwar34-bot/Sonora`, público) para poder subirlo.
- ❓ **YouTube Music en la TV desde Sonora:** posible con «Vincular con código
  de TV» de la app de YouTube del televisor (Sonora haría de control
  remoto). Por decidir si se hace.

- ❓ **Playlists duplicadas:** 542 de las 552 playlists son copias (167
  nombres repetidos, unas 3 veces cada uno; 131 vacías). Todas se crearon el
  13-10 en unos 20 minutos (las sincronizaciones se cruzaron) y no han vuelto
  a crearse. Propuesta: herramienta «Unir duplicadas» que junte las
  canciones en una sola y quite las copias vacías, solo en Sonora y con
  confirmación (nunca toca Spotify ni YouTube Music). Necesita el visto bueno
  del usuario porque quita playlists de la biblioteca.
- ⏳ **Estadísticas globales para recomendar mejor:** sumar Last.fm (gratis,
  artistas y canciones similares según lo que escucha todo el mundo) para
  ordenar las radios.

## Pendientes de la auditoría (de antes)

- ⏳ Probar de punta a punta cada conexión de cuentas (algunas necesitan que
  el usuario esté presente).
- ⏳ Revisar los demás temas en PC y en celular frente a Spotify y YouTube
  Music.
- ⏳ Revisar la calidad de las recomendaciones (Para ti, mixes, recomendadas de
  playlist, reproducción automática).
- ⏳ Completar la lista de funciones de Spotify que aún le faltan al
  reproductor.
- ⏳ Historial de YouTube Music para el DJ: requiere conectar la cuenta de
  YouTube Music.
- ❓ Enlace de invitación al Jam que abra Sonora directamente: necesita una
  página web intermedia (consultar antes, ver plataformas).

## Hecho recientemente

- ✅ 0.3.0: Jam en tiempo real (retoma al reabrir, entra en el punto exacto,
  comparte cola, pausas y saltos).
- ✅ 0.3.0: DJ sin «nuevos» que ya tenías; aprende de tus más escuchados de
  Spotify; voz natural en PC; frases variadas.
- ✅ 0.3.0: buscar y ordenar dentro de una playlist.
- ✅ 0.3.0: intro vertical de Mamut fija en el APK.
- ✅ 0.3.1 (sin compilar aún): duración guardada en el Historial; aviso de la
  descarga de la voz natural.
