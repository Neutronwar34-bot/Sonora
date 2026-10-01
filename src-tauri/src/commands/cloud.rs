//! Sonora account and friends (see `docs/specs/cloud.md`).

use tauri::AppHandle;

use crate::cloud_account::{self, CloudSignUpResult, CloudStatus};
use crate::cloud_social::{self, Friend, JamView, SharedPlaylist};
use crate::connect::{self, ConnectCommand, ConnectInfo};
use crate::error::{AppError, AppResult, ErrorCode};

#[tauri::command]
#[specta::specta]
pub async fn cloud_status(app: AppHandle) -> AppResult<CloudStatus> {
    cloud_account::status(&app).await
}

#[tauri::command]
#[specta::specta]
pub async fn cloud_sign_up(
    app: AppHandle,
    email: String,
    password: String,
    name: String,
) -> AppResult<CloudSignUpResult> {
    let r = cloud_account::sign_up(&app, &email, &password, &name).await?;
    if r.signed_in {
        spawn_sync(&app);
    }
    Ok(r)
}

#[tauri::command]
#[specta::specta]
pub async fn cloud_sign_in(app: AppHandle, email: String, password: String) -> AppResult<()> {
    cloud_account::sign_in(&app, &email, &password).await?;
    spawn_sync(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn cloud_sign_out(app: AppHandle) -> AppResult<()> {
    cloud_account::sign_out(&app).await
}

#[tauri::command]
#[specta::specta]
pub async fn cloud_set_name(app: AppHandle, name: String) -> AppResult<()> {
    cloud_account::set_name(&app, &name).await
}

/// Syncs the library with the cloud now.
#[tauri::command]
#[specta::specta]
pub async fn cloud_sync_now(app: AppHandle) -> AppResult<()> {
    crate::cloud_sync::run_once(&app)
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e))
}

fn spawn_sync(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::cloud_sync::run_once(&app).await;
    });
}

#[tauri::command]
#[specta::specta]
pub async fn friends_list(app: AppHandle) -> AppResult<Vec<Friend>> {
    cloud_social::friends(&app).await
}

#[tauri::command]
#[specta::specta]
pub async fn friends_add(app: AppHandle, code: String) -> AppResult<()> {
    cloud_social::add_friend(&app, &code).await
}

#[tauri::command]
#[specta::specta]
pub async fn friends_accept(app: AppHandle, friend_id: String) -> AppResult<()> {
    cloud_social::accept_friend(&app, &friend_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn friends_remove(app: AppHandle, friend_id: String) -> AppResult<()> {
    cloud_social::remove_friend(&app, &friend_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn shared_playlists(app: AppHandle) -> AppResult<Vec<SharedPlaylist>> {
    cloud_social::shared_with_me(&app).await
}

#[tauri::command]
#[specta::specta]
pub async fn shared_playlist_save(app: AppHandle, cloud_id: String) -> AppResult<()> {
    cloud_social::save_shared(&app, &cloud_id).await
}

/// Shares a playlist with friends; `editor` may edit it too.
#[tauri::command]
#[specta::specta]
pub async fn playlist_share(
    app: AppHandle,
    playlist_id: String,
    shared: bool,
    editor: Option<String>,
) -> AppResult<()> {
    cloud_social::share_playlist(&app, &playlist_id, shared, editor).await
}

/// Makes the Blend with a friend; returns the playlist id.
#[tauri::command]
#[specta::specta]
pub async fn blend_make(app: AppHandle, friend_id: String) -> AppResult<String> {
    cloud_social::make_blend(&app, &friend_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn jam_list(app: AppHandle) -> AppResult<Vec<JamView>> {
    cloud_social::jams(&app).await
}

#[tauri::command]
#[specta::specta]
pub async fn jam_start(app: AppHandle) -> AppResult<String> {
    cloud_social::start_jam(&app).await
}

#[tauri::command]
#[specta::specta]
pub async fn jam_join(app: AppHandle, jam_id: String) -> AppResult<()> {
    cloud_social::join_jam(&app, &jam_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn jam_leave(app: AppHandle) -> AppResult<()> {
    cloud_social::leave_jam(&app).await
}

/// This device and the other devices of the account (Connect).
#[tauri::command]
#[specta::specta]
pub async fn connect_info(app: AppHandle) -> AppResult<ConnectInfo> {
    connect::info(&app).await
}

/// Controls another device of the account.
#[tauri::command]
#[specta::specta]
pub async fn connect_command(
    app: AppHandle,
    device_id: String,
    command: ConnectCommand,
) -> AppResult<()> {
    connect::command(&app, &device_id, command).await
}

/// "Play here": moves what plays on `device_id` to this device.
#[tauri::command]
#[specta::specta]
pub async fn connect_transfer_here(app: AppHandle, device_id: String) -> AppResult<()> {
    connect::transfer_here(&app, &device_id).await
}

/// Moves what plays here to `device_id`.
#[tauri::command]
#[specta::specta]
pub async fn connect_transfer_to(app: AppHandle, device_id: String) -> AppResult<()> {
    connect::transfer_to(&app, &device_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn connect_set_name(app: AppHandle, name: String) -> AppResult<()> {
    connect::set_name(&app, &name).await
}
