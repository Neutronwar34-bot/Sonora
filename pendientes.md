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
4. ✅ **Pantalla principal:** poder cambiar entre Sonora, YouTube Music,
   Spotify o varias a la vez. Cada opción solo aparece si esa cuenta está
   conectada. *(0.3.1) Selector arriba del inicio (Todo · Sonora · YouTube
   Music · Spotify); solo salen las plataformas conectadas y la elección se
   recuerda.*
5. ✅ **Discord:** volver a explicar cómo se añade Sonora como app en Discord.
   *Explicado: discord.com/developers/applications → nueva aplicación
   «Sonora» → copiar el «Application ID» → Sonora: Ajustes → Cuentas →
   Discord, pegarlo, activar y guardar (Discord abierto en el PC).*
6. ✅ **Biblioteca:** botón de búsqueda para encontrar playlists por nombre.
   *(0.3.1) Buscador y orden (personalizado, modificadas recientemente,
   alfabético) en la pestaña Playlists.*
7. ✅ **Pantalla principal:** mostrar primero en las opciones deslizables el Descubrimiento semanal y las
   recomendaciones. *(0.3.1) «Tus mixes» empieza con Descubrimiento semanal
   (y el de tu género), Radar de novedades y el DJ; las recomendaciones
   («Porque escuchas…») van justo después, antes de lo escuchado.*
8. ✅ **Amigos:** mejorar la estructura y la estética. *(0.3.1) Solicitudes
   arriba; tarjeta grande del Jam; amigos en tarjetas con inicial de color y
   la portada de lo que escuchan (tocarla la pone aquí; barras animadas si
   suena ahora), «Unirme a su Jam», Blend y más opciones en «…»; tarjeta con
   tu código y copiar; playlists compartidas en tarjetas.*
9. ✅ **Secciones de Spotify:** ver si se pueden traer las secciones de
   descubrimiento de Spotify tal como Spotify las divide. *(0.3.1) Sí: en el
   inicio, opción «Spotify», con las secciones del inicio de Spotify («Hecho
   para ti», «Tus mixes más escuchados»…). Una playlist que ya está en Sonora
   se abre; otra se importa; álbumes y artistas abren la búsqueda. Necesita
   Spotify conectado en ese equipo (PC).*
10. ✅ **Canciones que no cruzaron:** poder escuchar un fragmento de cada una
    para decidir. *(0.3.1) Botón ▶ junto a cada opción: suena 20 s desde un
    tercio de la canción y se pausa (también en la revisión de las
    sincronizaciones).*
11. 🔧 **Android, pantalla principal:** no se puede deslizar libremente; si el
    dedo empieza sobre la portada de una playlist, no se mueve. *(0.3.1)
    Causa: las filas deslizables bloqueaban también el gesto vertical. Falta
    probarlo en el celular.*
12. ✅ **Letra:** poder ajustar la sincronización entre la letra y la música.
    *(0.3.1) Muchas letras llegaban sin tiempos: LRCLIB exigía coincidencia
    exacta y, si solo tenía el texto, no se buscaba una versión con tiempos.
    Ahora busca la sincronizada antes de conformarse, y las letras sin tiempos
    se vuelven a buscar cada semana. El ajuste «Sincronizar letra − / +»
    (0,25 s) ahora se ve con su nombre.*

## Pedidos del 22-10 (tarde)

- ✅ **Quitar la intro de Mamut** en PC y celular. *(0.3.1)*
- ✅ **Pantalla de carga con porcentaje** y que espere a que todo cargue (al
  abrir Biblioteca salía negro). *(0.3.1) Muestra el % real (ajustes,
  biblioteca, pantallas principales, fuentes y portadas); ya no se rinde a
  los 8 s (tope 25 s); Biblioteca dice «Cargando…» si se abre antes.*
- 🔧 **Actualizador automático desde GitHub.** *(0.3.1) Hecho en la app: busca
  sola la versión nueva y la instala (PC con firma; celular abre el
  instalador de Android). Falta: subir el proyecto a GitHub y publicar la
  primera release (el PC necesita sesión de GitHub CLI).*

## Hallazgos nuevos

- 🔧 **Proyecto en GitHub:** pasado a `D:\Repositorios\sonora` (repositorio
  `Neutronwar34-bot/Sonora`, público), con el historial de GitHub unido.
  Falta el `git push` (lo confirma el usuario). La carpeta vieja
  `D:\Repositorios\Reproductor musica\sonora` se puede borrar al cerrar VS
  Code; la copia anterior de GitHub quedó en `sonora-github-anterior`.
- ✅ **YouTube Music en la TV desde Sonora** *(0.3.1)*: «Dispositivos» →
  «Vincular una TV…» con el código de «Vincular con código de TV» de la app de
  YouTube del televisor; luego elegir la TV manda lo que suena (y lo que
  sigue, hasta 50 canciones) y aparece una barra con anterior, pausa,
  siguiente y «Dejar de usar la TV». En el celular, el botón de dispositivos
  está en «Ahora suena». *Sin TV para probarlo aquí: hay que probarlo en
  casa.*

- ✅ **Playlists duplicadas** *(0.3.1)*: 542 de las 552 playlists eran copias
  (crearse el 13-10 al cruzarse las sincronizaciones). En Biblioteca sale un
  aviso «Tienes N playlists repetidas» → «Revisar y unir»: de cada grupo se
  queda la de más canciones, recibe las canciones que le falten de las
  copias y las copias se quitan de Sonora (y de tu nube, para que no
  vuelvan). Copias ligadas a otra playlist distinta de Spotify o YouTube
  Music no se tocan. Nunca toca Spotify ni YouTube Music. Lo decide el
  usuario grupo a grupo.
- ✅ **Estadísticas globales para recomendar mejor** *(0.3.1)*: con la clave
  de Last.fm, cada semana se traen los artistas similares a tus 15 más
  escuchados (según lo que escucha todo el mundo); el filtro «encaja
  contigo» los deja pasar aunque no se conozca su género.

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

## Pedidos del 21-12

- 🔧 **Versión web de Sonora** (para meterla en RASTER). *Hecha y probada en
  local: misma interfaz, busca, reproduce, me gusta y playlists en el
  navegador; RASTER la puede incrustar y controlar. Falta que la publiques en
  Cloudflare Pages o Vercel (pasos en `web/README.md`) y ver si YouTube deja
  sacar el audio desde ese servidor; si no, suena con el reproductor de
  YouTube.*

## Hecho recientemente

- ✅ 0.3.0: Jam en tiempo real (retoma al reabrir, entra en el punto exacto,
  comparte cola, pausas y saltos).
- ✅ 0.3.0: DJ sin «nuevos» que ya tenías; aprende de tus más escuchados de
  Spotify; voz natural en PC; frases variadas.
- ✅ 0.3.0: buscar y ordenar dentro de una playlist.
- ✅ 0.3.0: intro vertical de Mamut fija en el APK. (22-10: el usuario pidió quitar la intro de Mamut en PC y celular; quitada en 0.3.1.)
- ✅ 0.3.1 (sin compilar aún): duración guardada en el Historial; aviso de la
  descarga de la voz natural.
