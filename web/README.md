# Sonora web

La misma interfaz de Sonora (temas, vistas, atajos, cola, letras) en el navegador, sin instalar nada. Sirve para probar y para meter Sonora en otras páginas (RASTER).

## Cómo está hecha

```
navegador                                   servidor (Cloudflare / Vercel / Node)
┌──────────────────────────────────────┐    ┌──────────────────────────────┐
│ src/ (la interfaz de siempre)        │    │ web/server/handler.ts        │
│ web/shim: reemplaza @tauri-apps/api  │    │  POST /api/yt/<endpoint>     │──▶ music.youtube.com
│ web/core: los comandos de Rust,      │───▶│  GET  /api/stream/<videoId>  │──▶ googlevideo (audio)
│   respondidos en el navegador        │    │  GET  /api/health            │
│ web/ytm.wasm: los parsers de Rust    │    └──────────────────────────────┘
│   (crates/ytm-wasm) en WebAssembly   │
└──────────────────────────────────────┘
```

- **La interfaz no cambia.** `vite --mode web` sustituye `@tauri-apps/api/*` por `web/shim/*`, y cada comando (`ytm_search`, `player_play`, `lib_set_liked`…) lo responde `web/core/commands.ts` con el mismo nombre y la misma forma que en Rust.
- **YouTube se lee con el código de escritorio.** Los parsers de `crates/ytm` se compilan a WebAssembly (`crates/ytm-wasm`, 230 KB). El servidor solo añade el contexto de Innertube y reenvía: no interpreta nada.
- **Audio:** `/api/stream/<id>` resuelve la canción con los mismos clientes de `resources/innertube-clients.json` (visionOS, Android VR, iOS) y pasa los bytes por rangos, sin anuncios. Si YouTube rechaza la IP del servidor, esa canción suena con el reproductor oficial de YouTube (iframe), y tras 3 fallos seguidos se usa ese directamente.
- **Biblioteca** (me gusta, playlists, historial, álbumes, artistas, ocultos, ajustes, la cola) en IndexedDB del navegador. Cada navegador tiene la suya.

### Qué no hay en la web

Solo existe en escritorio: descargas, archivos locales, el DJ, la sincronización con Spotify y YouTube Music, la nube de Sonora (cuentas, amigos, Jam, Conectar), estadísticas, Discord, Last.fm, la TV, el ecualizador y el crossfade (el audio lo toca el navegador), las portadas propias y las playlists inteligentes. El menú esconde esas secciones; los comandos que quedan responden «Disponible en la app de escritorio».

## Comandos

```
pnpm dev:web        # desarrollo en http://localhost:1430 (con /api incluido)
pnpm build:web      # dist-web/: el sitio + _worker.js (Cloudflare) + _routes.json
pnpm serve:web      # sirve dist-web con Node en http://localhost:8788 (PORT para cambiarlo)
pnpm web:wasm       # recompila web/ytm.wasm tras tocar crates/ytm (necesita el target wasm32-unknown-unknown)
```

`web/ytm.wasm` está en el repositorio, así que desplegar no necesita Rust.

## Publicarla

### Cloudflare Pages (como la landing de RASTER)

1. Cloudflare → Workers & Pages → Create → Pages → conectar el repositorio de GitHub.
2. Comando de build: `pnpm build:web`. Directorio de salida: `dist-web`.
3. Listo: `dist-web/_worker.js` atiende `/api/*` y el resto son archivos estáticos (`_routes.json` hace que el worker solo corra para `/api`).

Desde la terminal también sirve: `pnpm build:web && npx wrangler pages deploy dist-web`.

### Vercel

Importar el repositorio. `vercel.json` ya dice el comando (`pnpm build:web`), la carpeta (`dist-web`) y las rutas; `api/[...path].ts` es la función (Edge) de `/api/*`.

### Riesgo conocido

YouTube pide «confirma que no eres un bot» a muchas IPs de centros de datos. Búsqueda y navegación suelen funcionar igual; el audio por el puente puede fallar en el servidor y entonces se usa el reproductor de YouTube (con sus anuncios). Se ve en la práctica al desplegar: `GET /api/stream/<id>` devuelve 502 con el motivo.

Esto es para probar: Sonora no se distribuye como servicio (`docs/04-legal-y-riesgos.md`). Conviene no publicar la dirección.

## Meterla en otra página (RASTER)

```html
<iframe src="https://<tu-sonora-web>/" allow="autoplay; encrypted-media" style="border:0"></iframe>
```

Dentro de un iframe, Sonora habla por `postMessage` con el mismo estado y las mismas órdenes que el puente de escritorio (`src-tauri/src/raster.rs`):

| La página manda | Qué hace |
|---|---|
| `{ sonora: "orden", orden: "pausa" }` | pausa o reanuda |
| `{ sonora: "orden", orden: "siguiente" }` / `"anterior"` | cambia de canción |
| `{ sonora: "orden", orden: "volumen", v: 0.4 }` | volumen de 0 a 1 |
| `{ sonora: "orden", orden: "buscar", q: "morat" }` | abre la búsqueda con ese texto |
| `{ sonora: "orden", orden: "reproducir", q: "morat besos en guerra" }` | busca y reproduce la primera canción |
| `{ sonora: "orden", orden: "lista", q: "morat" }` | busca y devuelve las canciones en `resultados`, para pintarlas en la página |
| `{ sonora: "orden", orden: "tocar", i: 2 }` | reproduce la canción `i` de esa lista (las demás quedan en cola) |
| `{ sonora: "estado?" }` | pide el estado ahora |

| Sonora manda | Cuándo |
|---|---|
| `{ sonora: "listo" }` | al arrancar |
| `{ sonora: "estado", estado: { title, artists, cover, playing, positionMs, durationMs, volume, muted, hasNext, hasPrevious } }` | en cada cambio y cada segundo mientras suena |
| `{ sonora: "resultados", q, canciones: [{ title, artists, cover, durationMs }] }` | respuesta a `lista` (hasta 20) |
| `{ sonora: "error", orden, error }` | si una orden falla |

```js
const sonora = document.querySelector("iframe").contentWindow;
addEventListener("message", (e) => {
  if (e.data?.sonora === "estado") pintarPanel(e.data.estado);
});
sonora.postMessage({ sonora: "orden", orden: "reproducir", q: "karol g" }, "*");
```

Las órdenes solo tocan la reproducción y la búsqueda; ninguna lee ni cambia la biblioteca, así que cualquier página puede incrustarla. El navegador exige un toque del usuario antes de sonar la primera vez (`allow="autoplay"` en el iframe ayuda). La primera vez sale el aviso legal; se acepta una sola vez por navegador.
