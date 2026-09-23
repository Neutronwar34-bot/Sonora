# Spec: reproductor y cola (`src-tauri/src/player/`)

El estado del reproductor vive en Rust. La interfaz lo refleja.

## Modelo

```rust
pub struct PlayerState {
    pub queue: Queue,
    pub current: Option<QueueEntry>,
    pub status: PlaybackState,
    pub position_ms: u64,
    pub shuffle: bool,
    pub repeat: RepeatMode,          // Off, All, One
    pub volume: f32,
    pub muted: bool,
    pub sleep_timer: Option<SleepTimer>,
    pub autoplay_radio: bool,
}

pub struct Queue {
    pub context: PlayContext,        // de dónde se reprodujo: Playlist(id), Album(id), Artist(id), Search(query), Radio(seed), Liked, Local...
    pub user_queue: Vec<QueueEntry>, // "añadir a la cola" / "reproducir a continuación" (prioridad sobre el contexto)
    pub context_items: Vec<QueueEntry>,
    pub context_order: Vec<usize>,   // orden efectivo (permutación si shuffle)
    pub context_cursor: usize,
    pub history: Vec<QueueEntry>,    // para "anterior"
}
```

Igual que Spotify: la cola del usuario se reproduce antes de continuar con el contexto.

## Operaciones
- `play(context, start_index)`: reemplaza el contexto; conserva `user_queue`.
- `play_next(tracks)`: inserta al principio de `user_queue`.
- `add_to_queue(tracks)`: añade al final de `user_queue`.
- `remove(entry_id)`, `move(entry_id, new_index)`, `clear_user_queue()`.
- `next()`: user_queue → contexto → (repeat All: volver al inicio) → (autoplay: radio) → detener.
- `previous()`: si posición > 3 s, reinicia la pista; si no, va a la anterior del historial.
- `set_shuffle(on)`: genera una permutación Fisher-Yates del resto del contexto manteniendo la pista actual. **Aleatorio inteligente (F2):** evita dos pistas seguidas del mismo artista cuando sea posible.
- `set_repeat(mode)`.
- `sleep_timer(Minutes(n) | EndOfTrack)`: al vencer, baja el volumen en 10 s y pausa (F2).

## Precarga
- Al cambiar la pista actual o la cola: calcular las 2 siguientes efectivas, pedir su resolución al `resolver` y la precarga de los primeros 10 s a `cache`.
- Evento `NearEnd` del motor → `engine.preload_next(siguiente)`.

## Autoplay tipo radio (F2)
- Si la cola se agota y `autoplay_radio` está activo: pedir `ytm::get_watch_playlist(video_id_de_la_última, radio=true)`, filtrar pistas escuchadas en la última hora, añadir 25 al contexto con `PlayContext::Radio`.

## Historial de escuchas
- Una escucha se registra cuando se reproducen ≥ 30 s o ≥ 50% de la pista (lo que ocurra antes), con `played_ms`, `source_context` y timestamp. Alimenta estadísticas, mixes y scrobbling.
- "Saltada" se registra cuando se pasa a la siguiente antes de 30 s (útil para recomendaciones).

## Persistencia
- El estado de la cola (contexto, orden, cursor, posición) se guarda en SQLite con debounce de 2 s y al cerrar. Al abrir la app se restaura en pausa, en la misma posición.

## Eventos
- `player://state` con el `PlayerState` resumido (sin la cola completa) en cada cambio.
- `player://queue` con la vista de la cola (siguientes 100 entradas + total) cuando cambia.
- Posición por Channel a 4 Hz.
