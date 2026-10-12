# 11 · Verde (estilo Spotify)

Pedido del usuario (T5.45): «un tema que se vea como Spotify, pero que siga siendo optimizado».

## Idea
El escritorio de Spotify: paneles redondeados (8 px) sobre un marco negro, tipografía blanca y en negrita, textos secundarios en gris y un solo color, el verde. Nada de logos ni iconos copiados: solo colores, proporciones y comportamiento.

## Tokens
- Fondo de paneles `#121212`, marco y reproductor `#000`, elevado `#1f1f1f`.
- Texto `#fff`, secundario `#b3b3b3`, tenue `#7a7a7a`.
- Acento `#1ed760` (sobre negro); el acento no cambia con la portada (`wantsPalette: false`).
- Radios 4 / 8 / píldora. Filas de 56 px.
- Fuentes del sistema (Segoe UI en Windows, Roboto en Android): 0 KB extra.

## Detalle memorable
El botón verde de reproducir que sube sobre la esquina de la portada al pasar el ratón por una tarjeta, y la cabecera de cada página teñida con los colores de su portada (imagen ya difuminada por Rust, sin filtros CSS).

## Rendimiento
Sin fuentes, sin texturas, sin `backdrop-filter`. Solo se animan `transform`, `opacity` y fondos pequeños.
