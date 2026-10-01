# Spec: motor de audio (`crates/audio`)

## Objetivo
Reproducir audio con latencia mínima, transiciones sin silencio, crossfade, ecualizador y normalización, sin tocar el hilo de la interfaz y con uso de CPU casi nulo.

## Tubería

```
Fuente ──► Demux/Decode ──► Resample ──► DSP ──► Mezclador ──► Ring buffer ──► cpal (callback)
(archivo,   (symphonia;      (rubato,     (ganancia,  (crossfade/
 caché,      opus en F2)      a la tasa    EQ, speed)  gapless:
 HTTP)                        del disp.)               2 decks)
```

### Fuentes
- `FileSource`: archivo local o descargado.
- `CachedSource`: archivo completo en la caché de audio.
- `HttpRangeSource`: implementa `Read + Seek` (`symphonia::core::io::MediaSource`) sobre una URL de googlevideo. Pide rangos de hasta 10 MB, mantiene un mapa de bloques descargados, escribe lo descargado en un archivo `.part` de la caché y, si se completa, lo promueve a la caché. Un seek hace una nueva petición de rango al offset calculado.
- Todas las fuentes exponen `is_seekable()` y `byte_len()` cuando se conoce (`contentLength` del formato).

### Decodificación
- F1: contenedor MP4/M4A con AAC-LC (formato de YouTube `itag 140`, ~128 kbps; `itag 141` 256 kbps con Premium), además de MP3/FLAC/OGG/WAV para archivos locales.
- F2: WebM/Opus (`itag 251`, ~160 kbps). Desde T5.2 se decodifica con libopus (`symphonia-adapter-libopus`), >100x tiempo real; el decodificador Rust puro anterior iba a 1,5x y provocaba cortes. Ajuste «Formato del audio»: Calidad alta (Opus 251 → AAC 141 → AAC 140) o Compatible (AAC 141 → 140).
- Fundidos de transporte (T5.x): pausar, reanudar, cambiar de canción y buscar funden en 120 ms (`TRANSPORT_FADE_SECONDS`); el volumen sigue con la rampa de 10 ms.
- El decodificador corre en un hilo propio por deck; produce bloques de `f32` intercalados.

### Resample
- `rubato` a la tasa nativa del dispositivo. Si coinciden, se omite.
- La velocidad de reproducción de tipo "vapor" (cambia tono y tempo) se implementa variando la razón del resampler. La velocidad que preserva el tono es opcional en F3.

### DSP (orden)
1. Ganancia de normalización (dB → lineal).
2. Ecualizador de 10 bandas (31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz), biquads peaking de Q≈1.41, bandas extremas shelving. Coeficientes recalculados fuera del callback y sustituidos de forma atómica.
3. Limitador suave para evitar clipping cuando el EQ sube.
4. Volumen del usuario con curva perceptual (exponencial) y rampa de 10 ms para evitar clics.

### Mezclador: gapless y crossfade
- Dos "decks" (A y B). El deck siguiente se prepara (fuente abierta, decodificador listo, primeros bloques en memoria) 15 s antes del final del actual.
- Gapless (crossfade = 0): al terminar las muestras del deck A, el siguiente bloque viene del deck B sin hueco.
- Crossfade (1–12 s): curva de potencia constante (`cos/sin`). Se desactiva automáticamente dentro de un mismo álbum reproducido en orden (álbumes continuos como los en vivo).
- Recortar silencios iniciales y finales es opcional (umbral −60 dBFS) y viene desactivado por defecto.

### Normalización
- Streams de YouTube: la respuesta del endpoint `player` incluye `playerConfig.audioConfig.loudnessDb`. Ganancia = `objetivo − loudnessDb` con objetivo configurable (por defecto 0 dB relativo al nivel de referencia de YouTube, equivalente a unos −14 LUFS), limitada a ±12 dB.
- Archivos locales y descargados: loudness EBU R128 calculado con `ebur128` en segundo plano la primera vez y guardado en la tabla `tracks`.
- Modos: apagado, por pista, por álbum (usa la media del álbum si está disponible).

### Salida
- `cpal` con el dispositivo por defecto o el elegido en ajustes. Detecta cambios de dispositivo (auriculares desconectados) y reabre el stream sin perder la posición.
- Tamaño de buffer por defecto ~20 ms; ring buffer de ~200 ms entre mezclador y callback.
- **Callback de tiempo real:** solo copia del ring buffer al buffer de salida. Sin asignaciones, sin locks, sin logs. Si el ring buffer se vacía, rellena con silencio y cuenta un "underrun" en una variable atómica.

## API pública (orientativa)

```rust
pub struct AudioEngine { /* handle; el trabajo ocurre en hilos internos */ }

impl AudioEngine {
    pub fn new(config: EngineConfig) -> Result<(Self, EngineEvents), AudioError>;
    pub fn load(&self, item: PlayableItem, start_at: Duration, autoplay: bool);
    pub fn preload_next(&self, item: PlayableItem);   // prepara el deck B
    pub fn clear_next(&self);
    pub fn play(&self);
    pub fn pause(&self);
    pub fn seek(&self, pos: Duration);
    pub fn set_volume(&self, v: f32);                 // 0.0–1.0
    pub fn set_eq(&self, bands: [f32; 10], preamp: f32);
    pub fn set_crossfade(&self, secs: f32);
    pub fn set_normalization(&self, mode: NormMode, target_db: f32);
    pub fn set_speed(&self, ratio: f32, mode: SpeedMode);
    pub fn set_output_device(&self, id: Option<String>);
    pub fn subscribe_levels(&self, on: bool);          // RMS por canal a 30 Hz
}

pub enum EngineEvent {
    StateChanged(PlaybackState),       // Loading, Playing, Paused, Stopped, Buffering
    Position { pos_ms: u64, dur_ms: u64 }, // 4 Hz
    TrackStarted(TrackId),             // incluye la transición gapless/crossfade
    TrackEnded(TrackId),
    NearEnd(TrackId),                  // 15 s antes del final → pedir preload
    Levels { l: f32, r: f32 },         // solo si hay suscripción
    Error(AudioError),
}
```

`PlayableItem` contiene el id de la pista, la fuente (`File`, `Cached`, `Http { url, content_length, mime }`) y la ganancia de normalización.

## Implementación F1 (T1.3)
- Hilos: `sonora-audio-engine` (comandos, decodificación, remuestreo, relleno del ring buffer), `sonora-audio-out` (dueño del `cpal::Stream`, que no es `Send`) y `sonora-http-source` por cada fuente HTTP.
- El dispositivo se abre en la primera carga, no al arrancar la app. Sin pista cargada, el hilo del motor se bloquea en el canal de comandos (0 despertares).
- Pausa, volumen y seek sin clics: el callback aplica una rampa lineal de 10 ms hacia `volumen` o `0` (atómicos), deja de consumir cuando la pausa llega a silencio (reanudar continúa exactamente) y el seek vacía el ring buffer mediante un contador de generación que el callback reconoce, sin asignar memoria.
- La posición se calcula con los frames entregados al dispositivo (`frames_played`) desde la última carga/seek: no depende del decodificador.
- `HttpRangeSource`: memoria del tamaño del recurso con mapa de bloques de 64 KB; un hilo descarga rangos de ≤ 10 MB siguiendo al lector y reinicia la descarga si el lector salta lejos. Un 4xx o 3 fallos seguidos hacen fallar las lecturas (evento `Error { recoverable: true }` para que el reproductor re-resuelva). La escritura del `.part` en la caché queda para T1.5.
- Seek preciso: `SeekMode::Accurate` y descarte de los frames entre el paquete encontrado y el instante pedido.
- Medido en la máquina de desarrollo: clic → reproduciendo 343 ms en streaming (más ~550 ms de resolución) y 22 ms desde archivo.
- Pendiente de probar con hardware: reapertura tras desconectar el dispositivo (implementada vía el callback de error de cpal).

## Errores y recuperación
- Si falla una petición HTTP (403 por URL caducada): pedir al resolutor una URL nueva y continuar desde la posición actual sin avisar al usuario.
- Tras 3 fallos seguidos de la misma pista: saltar a la siguiente y mostrar un aviso discreto.
- Underruns: si hay más de 3 en 10 s, aumentar el ring buffer temporalmente y registrar en el log.

## Pruebas
- Unitarias del EQ (respuesta en frecuencia de cada banda), curva de crossfade, cálculo de ganancia.
- Integración con archivos de prueba cortos generados en el test (seno de 1 s en M4A/MP3/Opus) para gapless: la unión no debe tener muestras a cero.
- Test de `HttpRangeSource` con un servidor HTTP local (`axum` o `hyper` en dev-dependencies) que sirve un archivo con rangos.
