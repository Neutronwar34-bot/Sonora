use serde::Serialize;
use sonora_resolver::health::RouteStats;
use sonora_resolver::ytdlp::ToolStatus;
use specta::Type;
use tauri::State;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Type)]
pub struct ToolsStatus {
    pub yt_dlp: ToolStatus,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct Diagnostics {
    pub version: String,
    pub startup_ms: Option<u64>,
    /// Resolver latency and failures per route.
    pub routes: Vec<RouteStats>,
    pub tools: ToolsStatus,
}

fn yt_dlp_status(state: &AppState) -> ToolStatus {
    state
        .resolver
        .as_ref()
        .and_then(|r| r.ytdlp())
        .map(|y| y.status())
        .unwrap_or_default()
}

/// Installed version and last check of the external tools.
#[tauri::command]
#[specta::specta]
pub fn tools_status(state: State<'_, AppState>) -> ToolsStatus {
    ToolsStatus {
        yt_dlp: yt_dlp_status(&state),
    }
}

/// Installs or updates yt-dlp now.
#[tauri::command]
#[specta::specta]
pub async fn tools_update(state: State<'_, AppState>) -> AppResult<ToolsStatus> {
    let ytdlp = state
        .resolver
        .as_ref()
        .and_then(|r| r.ytdlp())
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "yt-dlp manager unavailable"))?
        .clone();
    if ytdlp.is_installed() {
        ytdlp.update().await?;
    } else {
        ytdlp.install().await?;
    }
    Ok(ToolsStatus {
        yt_dlp: ytdlp.status(),
    })
}

#[tauri::command]
#[specta::specta]
pub fn diagnostics(state: State<'_, AppState>) -> Diagnostics {
    Diagnostics {
        version: env!("CARGO_PKG_VERSION").into(),
        startup_ms: crate::perf::startup_ms(),
        routes: state
            .resolver
            .as_ref()
            .map(|r| r.routes())
            .unwrap_or_default(),
        tools: ToolsStatus {
            yt_dlp: yt_dlp_status(&state),
        },
    }
}

/// Installs yt-dlp if missing and updates it weekly, off the startup path.
pub fn spawn_tool_maintenance(state: &AppState) {
    let Some(ytdlp) = state.resolver.as_ref().and_then(|r| r.ytdlp()).cloned() else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        if let Err(e) = ytdlp
            .ensure_fresh(sonora_resolver::ytdlp::UPDATE_EVERY)
            .await
        {
            tracing::warn!("yt-dlp maintenance failed (will retry next start): {e}");
        }
    });
}
