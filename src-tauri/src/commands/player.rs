//! Player and queue commands (see `docs/specs/ipc-contract.md`).

use std::sync::Arc;

use sonora_common::Track;
use tauri::State;
use tauri::ipc::Channel;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::player::queue::{PlayContext, RepeatMode};
use crate::player::{Levels, Player, PlayerStateView, PositionUpdate, QueueView};

type P<'a> = State<'a, Arc<Player>>;

/// Max tracks accepted per call (IPC messages stay small).
const MAX_TRACKS: usize = 500;

fn check_len(tracks: &[Track]) -> AppResult<()> {
    if tracks.len() > MAX_TRACKS {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            format!("at most {MAX_TRACKS} tracks per call"),
        ));
    }
    Ok(())
}

/// Replaces the playback context with `tracks` and starts at `start_index`.
#[tauri::command]
#[specta::specta]
pub fn player_play(
    player: P<'_>,
    context: PlayContext,
    tracks: Vec<Track>,
    start_index: u32,
) -> AppResult<()> {
    check_len(&tracks)?;
    player.play(context, tracks, start_index as usize);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn player_toggle(player: P<'_>) {
    player.toggle();
}

#[tauri::command]
#[specta::specta]
pub fn player_pause(player: P<'_>) {
    player.pause();
}

#[tauri::command]
#[specta::specta]
pub fn player_resume(player: P<'_>) {
    player.resume();
}

#[tauri::command]
#[specta::specta]
pub fn player_next(player: P<'_>) {
    player.next();
}

#[tauri::command]
#[specta::specta]
pub fn player_previous(player: P<'_>) {
    player.previous();
}

#[tauri::command]
#[specta::specta]
pub fn player_seek(player: P<'_>, ms: u32) {
    player.seek(u64::from(ms));
}

/// Volume 0–1 (perceptual curve applied by the engine).
#[tauri::command]
#[specta::specta]
pub fn player_set_volume(player: P<'_>, volume: f32) {
    player.set_volume(volume);
}

#[tauri::command]
#[specta::specta]
pub fn player_set_muted(player: P<'_>, muted: bool) {
    player.set_muted(muted);
}

#[tauri::command]
#[specta::specta]
pub fn player_set_shuffle(player: P<'_>, shuffle: bool) {
    player.set_shuffle(shuffle);
}

/// Smart shuffle on or off (on also turns shuffle on).
#[tauri::command]
#[specta::specta]
pub fn player_set_smart_shuffle(player: P<'_>, on: bool) {
    player.set_smart_shuffle(on);
}

#[tauri::command]
#[specta::specta]
pub fn player_set_repeat(player: P<'_>, mode: RepeatMode) {
    player.set_repeat(mode);
}

/// Pause after `minutes`, or at the end of the current track (`end_of_track`);
/// `minutes = null` and `end_of_track = false` cancel the timer.
#[tauri::command]
#[specta::specta]
pub fn player_set_sleep_timer(player: P<'_>, minutes: Option<u32>, end_of_track: bool) {
    player.set_sleep_timer(minutes, end_of_track);
}

#[tauri::command]
#[specta::specta]
pub fn player_state(player: P<'_>) -> PlayerStateView {
    player.state()
}

/// Streams `{ pos_ms, dur_ms }` at 4 Hz while playing (replaces any previous channel).
#[tauri::command]
#[specta::specta]
pub fn player_subscribe_position(player: P<'_>, channel: Channel<PositionUpdate>) {
    player.subscribe_position(channel);
}

/// Streams `{ l, r }` output levels at 30 Hz (for themes that show them).
#[tauri::command]
#[specta::specta]
pub fn player_subscribe_levels(player: P<'_>, channel: Channel<Levels>) {
    player.subscribe_levels(channel);
}

/// Stops the level streams.
#[tauri::command]
#[specta::specta]
pub fn player_unsubscribe_levels(player: P<'_>) {
    player.unsubscribe_levels();
}

/// A page of the upcoming queue (user queue first, then the context).
#[tauri::command]
#[specta::specta]
pub fn queue_get(player: P<'_>, offset: u32, limit: u32) -> QueueView {
    player.queue_page(offset as usize, limit as usize)
}

#[tauri::command]
#[specta::specta]
pub fn queue_play_next(player: P<'_>, tracks: Vec<Track>) -> AppResult<()> {
    check_len(&tracks)?;
    player.edit_queue(|q| q.play_next(tracks));
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn queue_add(player: P<'_>, tracks: Vec<Track>) -> AppResult<()> {
    check_len(&tracks)?;
    player.edit_queue(|q| q.add_to_queue(tracks));
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn queue_remove(player: P<'_>, entry_ids: Vec<u32>) {
    player.edit_queue(|q| q.remove(&entry_ids));
}

/// Moves a user-queue entry to `index` within the user queue.
#[tauri::command]
#[specta::specta]
pub fn queue_move(player: P<'_>, entry_id: u32, index: u32) {
    player.edit_queue(|q| {
        q.move_entry(entry_id, index as usize);
    });
}

#[tauri::command]
#[specta::specta]
pub fn queue_clear(player: P<'_>) {
    player.edit_queue(|q| q.clear_user_queue());
}
