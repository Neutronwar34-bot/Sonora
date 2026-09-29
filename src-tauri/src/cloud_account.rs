//! Sonora account in the cloud (docs/specs/cloud.md): the Supabase client
//! with the session kept in the OS keychain, and the public profile (name
//! and friend code).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sonora_cloud::{Cloud, CloudConfig, CloudError, Session, SignUp, eq};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::error::{AppError, AppResult, ErrorCode};
use crate::secrets;

/// The user's project. Both values are public by design (row level
/// security protects the data); the secret keys are never used.
pub const PROJECT_URL: &str = "https://orntfbsycrbtiblfouyi.supabase.co";
pub const PUBLISHABLE_KEY: &str = "sb_publishable_I3WiqowDa6WLyRmeP353uA_mO_WTgmN";

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
pub struct CloudProfile {
    pub id: String,
    pub display_name: String,
    pub friend_code: String,
}

#[derive(Debug, Clone, Default, Serialize, Type)]
pub struct CloudStatus {
    pub signed_in: bool,
    pub email: Option<String>,
    pub profile: Option<CloudProfile>,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct CloudSignUpResult {
    pub signed_in: bool,
    /// The project asks to confirm the email first.
    pub confirm_email: bool,
}

fn saved_session() -> Option<Session> {
    serde_json::from_str(&secrets::get(secrets::CLOUD_SESSION)?).ok()
}

fn store_session(session: Option<&Session>) {
    match session.and_then(|s| serde_json::to_string(s).ok()) {
        Some(json) => {
            if let Err(e) = secrets::set(secrets::CLOUD_SESSION, &json) {
                tracing::warn!("cannot store the cloud session: {}", e.message);
            }
        }
        None => secrets::delete(secrets::CLOUD_SESSION),
    }
}

/// Creates the client (restoring the saved session) at startup.
pub fn start(app: &AppHandle) {
    let cloud = Arc::new(Cloud::new(
        sonora_common::http::client(),
        CloudConfig {
            url: PROJECT_URL.into(),
            key: PUBLISHABLE_KEY.into(),
        },
        saved_session(),
        Arc::new(store_session),
    ));
    app.manage(cloud);
}

pub fn cloud(app: &AppHandle) -> AppResult<Arc<Cloud>> {
    app.try_state::<Arc<Cloud>>()
        .map(|c| c.inner().clone())
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "cloud client unavailable"))
}

pub fn cloud_err(e: CloudError) -> AppError {
    let code = match &e {
        CloudError::NotSignedIn | CloudError::Auth(_) | CloudError::EmailNotConfirmed => {
            ErrorCode::InvalidInput
        }
        CloudError::Http(_) | CloudError::Api { .. } => ErrorCode::Network,
    };
    AppError::new(code, e.to_string())
}

async fn profile(cloud: &Cloud) -> AppResult<Option<CloudProfile>> {
    let Some(uid) = cloud.user_id() else {
        return Ok(None);
    };
    let rows: Vec<CloudProfile> = cloud
        .select(
            "profiles",
            &format!("select=id,display_name,friend_code&id={}", eq(&uid)),
        )
        .await
        .map_err(cloud_err)?;
    Ok(rows.into_iter().next())
}

pub async fn status(app: &AppHandle) -> AppResult<CloudStatus> {
    let cloud = cloud(app)?;
    if !cloud.signed_in() {
        return Ok(CloudStatus::default());
    }
    // Offline: still signed in, just without the profile.
    let profile = profile(&cloud).await.unwrap_or(None);
    Ok(CloudStatus {
        signed_in: cloud.signed_in(),
        email: cloud.email(),
        profile,
    })
}

pub async fn sign_up(
    app: &AppHandle,
    email: &str,
    password: &str,
    name: &str,
) -> AppResult<CloudSignUpResult> {
    let cloud = cloud(app)?;
    match cloud
        .sign_up(email, password, name)
        .await
        .map_err(cloud_err)?
    {
        SignUp::SignedIn(_) => Ok(CloudSignUpResult {
            signed_in: true,
            confirm_email: false,
        }),
        SignUp::ConfirmEmail => Ok(CloudSignUpResult {
            signed_in: false,
            confirm_email: true,
        }),
    }
}

pub async fn sign_in(app: &AppHandle, email: &str, password: &str) -> AppResult<()> {
    cloud(app)?
        .sign_in(email, password)
        .await
        .map(drop)
        .map_err(cloud_err)
}

pub async fn sign_out(app: &AppHandle) -> AppResult<()> {
    cloud(app)?.sign_out().await;
    Ok(())
}

pub async fn set_name(app: &AppHandle, name: &str) -> AppResult<()> {
    let cloud = cloud(app)?;
    let uid = cloud
        .user_id()
        .ok_or_else(|| cloud_err(CloudError::NotSignedIn))?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "name must have 1–40 characters",
        ));
    }
    cloud
        .update(
            "profiles",
            &format!("id={}", eq(&uid)),
            &serde_json::json!({ "display_name": name }),
        )
        .await
        .map_err(cloud_err)
}
