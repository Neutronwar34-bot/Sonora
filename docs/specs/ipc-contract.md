# Spec: contrato IPC

Los tipos se definen en Rust y se generan en TypeScript con `tauri-specta` (archivo `src/ipc/bindings.ts`, generado; no editar a mano). Todas las funciones devuelven `Result<T, AppError>` con `AppError { code, message }` serializable.

## Comandos (por dominio; lista orientativa, se amplía según avance)

**Reproductor:** `player_play(context, start_index)`, `player_play_tracks(tracks, start_index)`, `player_toggle()`, `player_pause()`, `player_resume()`, `player_next()`, `player_previous()`, `player_seek(ms)`, `player_set_volume(v)`, `player_set_muted(b)`, `player_set_shuffle(b)`, `player_set_repeat(mode)`, `player_state()`, `player_subscribe_position(channel)`, `player_subscribe_levels(channel)`, `player_unsubscribe_levels()`.

**Cola:** `queue_get(offset, limit)`, `queue_play_next(tracks)`, `queue_add(tracks)`, `queue_remove(entry_ids)`, `queue_move(entry_id, index)`, `queue_clear()`.

**Audio (F2):** `audio_set_eq(bands, preamp)`, `audio_eq_presets()`, `audio_set_crossfade(secs)`, `audio_set_normalization(mode, target)`, `audio_set_speed(ratio, mode)`, `audio_devices()`, `audio_set_device(id)`, `player_sleep_timer(spec)`.

**Catálogo (YTM):** `ytm_search(query, filter, continuation)`, `ytm_suggestions(query)`, `ytm_home(continuation)`, `ytm_artist(id)`, `ytm_artist_albums(id, kind)`, `ytm_album(id)`, `ytm_playlist(id, continuation)`, `ytm_radio(video_id)`, `ytm_charts(country)`, `ytm_moods()`, `ytm_mood_playlists(params)`, `ytm_new_releases()`.

**Biblioteca:** `lib_tracks_range(filter, sort, offset, limit)`, `lib_tracks_count(filter)`, `lib_search(query, limit)`, `lib_set_liked(track, liked)`, `lib_save_album(id, saved)`, `lib_follow_artist(id, followed)`, `lib_recent(limit)`, `lib_history(offset, limit)`, `lib_search_history()`, `lib_import_folders(paths)` (F2).

**Playlists:** `pl_list()`, `pl_get(id)`, `pl_items_range(id, offset, limit)`, `pl_create(name, folder?)`, `pl_update(id, patch)`, `pl_delete(id)`, `pl_duplicate(id)`, `pl_add(id, tracks, position?)`, `pl_remove(id, item_ids)`, `pl_move_item(id, item_id, before?, after?)`, `pl_set_cover(id, path)`, `folder_*` (F2), `pl_smart_preview(rules)` (F2), `pl_find_duplicates(id)` (F2), `pl_merge(ids, name)` (F2), `pl_export(id, format, path)` (F2), `pl_import(path)` (F2).

**Descargas:** `dl_enqueue(target)` (pista, álbum, playlist), `dl_list(offset, limit)`, `dl_pause(ids)`, `dl_resume(ids)`, `dl_cancel(ids)`, `dl_retry_failed()`, `dl_remove_file(track)`.

**Letras e integraciones (F2):** `lyrics_get(track)`, `lyrics_set_offset(track, ms)`, `scrobble_connect(service)`, `scrobble_disconnect(service)`.

**Sync (F3):** `sync_connect(provider)`, `sync_disconnect(provider)`, `sync_remote_playlists(provider)`, `sync_start(job_spec)`, `sync_jobs()`, `sync_job(id)`, `sync_review_items(job_id)`, `sync_resolve_item(item_id, choice)`, `sync_resume(job_id)`, `sync_cancel(job_id)`.

**Ajustes y sistema:** `settings_get()`, `settings_set(patch)`, `storage_usage()`, `cache_clear(kind)`, `tools_status()` (yt-dlp/ffmpeg: versión, última comprobación), `tools_update()`, `diagnostics()` (latencias del resolutor, underruns, versión), `app_ready()` (marca de rendimiento), `open_external(url)`.

## Eventos
| Evento | Carga | Frecuencia |
|---|---|---|
| `player://state` | `PlayerStateView` | en cada cambio |
| `player://queue` | `QueueView` (siguientes 100 + total) | en cada cambio |
| Channel de posición | `{ pos_ms, dur_ms }` | 4 Hz, solo con suscripción |
| Channel de niveles | `{ l, r }` | 30 Hz, solo con suscripción |
| `library://changed` | `{ scopes: ["liked", "playlists", "playlist:<id>", ...] }` | con debounce de 100 ms |
| `downloads://progress` | lista de cambios | cada 500 ms mientras haya actividad |
| `sync://progress` | estado del trabajo | cada 500 ms |
| `app://toast` | `{ kind, message_key, params }` | puntual |
| `app://network` | `{ online }` | en cada cambio |

## Reglas
- Ninguna respuesta con más de 500 elementos: paginar.
- Binarios (imágenes, audio) nunca por IPC: protocolos `sonora://`.
- Los comandos lentos (> 50 ms) son `async` y no bloquean el hilo de comandos.
- Enteros de 64 bits (`u64`/`i64`, milisegundos y timestamps) se exportan como `number` (`dangerously_cast_bigints_to_number`): los valores reales caben en 2^53.
- `settings_set(patch)`: `SettingsPatch` reemplaza secciones completas (cada campo es una sección opcional). Los tipos de ajustes no usan `#[serde(default)]` (volvería opcionales los campos en TS); la tolerancia a campos nuevos o inválidos está en la carga (`Settings::from_sections`, fusión JSON sobre los valores por defecto).
- `src/ipc/bindings.ts` se regenera al arrancar en debug y con `SONORA_UPDATE_BINDINGS=1 cargo test -p sonora bindings`; el test `bindings_are_up_to_date` falla si está desactualizado.
