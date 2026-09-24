# Spec: resolutor de streams (`crates/resolver`)

## Objetivo
Dado un `video_id`, obtener una URL de audio directa en el menor tiempo posible, con respaldo robusto.

## Orden de resolución
1. **Caché de URLs** (tabla `stream_urls`): si existe y le quedan más de 30 min antes de `expire`, usarla. Costo ≈ 0.
2. **Ruta rápida — Innertube `player`** desde Rust:
   - POST a `https://www.youtube.com/youtubei/v1/player` (o el host que corresponda al cliente) con `videoId` y el contexto de uno de los clientes definidos en `resources/innertube-clients.json`.
   - Se prueban los clientes en el orden del JSON. Hay que usar clientes que devuelvan URLs directas sin firma cifrada. Cuáles funcionan cambia con el tiempo: al implementar y cuando falle, consultar `yt_dlp/extractor/youtube/` (constante `INNERTUBE_CLIENTS` y la lógica de selección de clientes) y actualizar el JSON.
   - De `streamingData.adaptiveFormats`, filtrar solo audio y elegir según preferencia: F1: `140` (AAC 128) → `141` si existe; F2 en adelante: `251` (Opus) → `141` → `140`. Guardar `contentLength`, `mimeType`, `bitrate`, `approxDurationMs` y `playerConfig.audioConfig.loudnessDb`.
   - Si el formato trae `signatureCipher` en vez de `url`, o la respuesta indica que se requiere PO token, esta ruta se da por fallida para ese cliente.
3. **Respaldo — yt-dlp**:
   - `yt-dlp -J --no-playlist -f "bestaudio[ext=m4a]/bestaudio" https://music.youtube.com/watch?v=<id>` (en F2, preferir Opus: `-f "251/141/140/bestaudio"`).
   - Parsear el JSON: `url`, `filesize`, `ext`, `acodec`, `http_headers` (usar esas cabeceras en las peticiones de audio).
   - Timeout 20 s.

## Estado observado (2026-09, T1.2)
- El cliente sin JS por defecto de yt-dlp es **`visionos`** (`VISIONOS` 1.02, id 101): devuelve `url` directa en los formatos de audio (139/140/249/250/251), `loudnessDb` en `playerConfig.audioConfig` y no exige PO token para las descargas por rangos (206 verificado). `android_vr` e `ios` quedan como alternativas en el JSON.
- **Sin `visitorData` las canciones ATV devuelven `LOGIN_REQUIRED` ("confirma que no eres un bot").** Cada host obtiene su visitor id con `POST /youtubei/v1/visitor_id` y lo envía en `context.client.visitorData` y `X-Goog-Visitor-Id`. Tras un fallo del cliente se descarta y se pide otro.
- Clasificación de `playabilityStatus`: `OK`; `LOGIN_REQUIRED` → fallo del cliente (cuenta para su salud); `ERROR` → el vídeo no existe (se devuelve `Unplayable` sin probar más rutas); el resto (`UNPLAYABLE`, comprobaciones de edad o contenido) → ambiguo: se prueba la siguiente ruta sin penalizar al cliente (el cliente WEB sin sesión devuelve `UNPLAYABLE` "Es necesario volver a cargar la página").
- Un error de conexión o timeout no penaliza a ningún cliente (evita desactivar la ruta rápida estando sin red).
- Medido en la máquina de desarrollo: ~140 ms por resolución con `visionos` (≈450 ms la primera, que incluye el visitor id).
- Las URLs guardadas en `stream_urls` y los fixtures contienen `ip=`: `scripts/record-fixtures.mjs` la reemplaza por `0.0.0.0`.

## Salud de las rutas
- Contador de fallos de la ruta rápida por cliente. Si un cliente falla 5 veces seguidas, se salta durante 1 h. Si todos fallan, la ruta rápida se desactiva 24 h y se usa directamente yt-dlp.
- Se registra la latencia de cada ruta (media móvil) para el informe de rendimiento y la pantalla de diagnóstico en ajustes.

## Gestor de yt-dlp
- Ubicación: `<app_data>/bin/yt-dlp(.exe)`, con su estado (versión, última comprobación) en `<app_data>/bin/yt-dlp.json`. En Windows se lanza con `CREATE_NO_WINDOW` para que no aparezca una consola.
- La comprobación arranca 10 s después del inicio, en segundo plano.
- Primer arranque (en segundo plano, fuera del camino crítico): descargar el binario oficial de la última release de GitHub (`yt-dlp.exe` en Windows, `yt-dlp_macos` en macOS, `yt-dlp_linux` / `yt-dlp_linux_aarch64` en Linux), verificar el SHA-256 contra `SHA2-256SUMS` de la misma release, marcar como ejecutable.
- Actualización: al arrancar, si la última comprobación fue hace más de 7 días, ejecutar `yt-dlp -U` en segundo plano. También cuando la ruta de yt-dlp falla con un error de extracción.
- Si no hay red o falla la descarga, la app sigue funcionando con la ruta rápida y reintenta más tarde.
- La versión instalada y la fecha de la última comprobación se muestran en ajustes.

## API

```rust
pub async fn resolve(&self, video_id: &str, prefs: &AudioPrefs) -> Result<ResolvedStream, ResolveError>;
pub async fn prefetch(&self, video_ids: &[String]); // resolución en paralelo (máx. 2 concurrentes)
pub fn invalidate(&self, video_id: &str);          // tras un 403

pub struct ResolvedStream { pub url: String, pub headers: Vec<(String, String)>, pub mime: String, pub codec: Codec, pub bitrate: u32, pub content_length: Option<u64>, pub duration_ms: Option<u64>, pub loudness_db: Option<f32>, pub expires_at: i64, pub via: ResolveRoute }
```

## Descarga de audio (común con `downloads` y la caché)
- Peticiones por rangos de ≤ 10 MB (`Range: bytes=a-b`). Pedir más de golpe provoca limitación de velocidad por parte de YouTube.
- Si una respuesta devuelve 403: `invalidate` + `resolve` y continuar desde el mismo byte.

## Pruebas
- Parsing de respuestas `player` grabadas (con y sin `signatureCipher`, con error de reproducción, con PO token requerido).
- Selección de formato según preferencias.
- Lógica de salud de rutas con relojes simulados.
- Test `#[ignore]` de extremo a extremo con la red real.
