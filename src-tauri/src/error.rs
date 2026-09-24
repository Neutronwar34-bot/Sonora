use serde::Serialize;
use specta::Type;

/// Stable error codes the UI can branch on. Variants are part of the IPC
/// contract even before a command uses them.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Internal,
    NotFound,
    InvalidInput,
    Network,
    Database,
    NotReady,
}

/// Error returned by every IPC command.
#[derive(Debug, Clone, Serialize, Type, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }
}

impl From<sonora_common::Error> for AppError {
    fn from(e: sonora_common::Error) -> Self {
        let code = match e {
            sonora_common::Error::Http(_) => ErrorCode::Network,
            _ => ErrorCode::Internal,
        };
        Self::new(code, e.to_string())
    }
}

impl From<sonora_library::Error> for AppError {
    fn from(e: sonora_library::Error) -> Self {
        Self::new(ErrorCode::Database, e.to_string())
    }
}

impl From<sonora_ytm::Error> for AppError {
    fn from(e: sonora_ytm::Error) -> Self {
        let code = match e {
            sonora_ytm::Error::Config(_) | sonora_ytm::Error::Common(_) => ErrorCode::Internal,
            _ => ErrorCode::Network,
        };
        Self::new(code, e.to_string())
    }
}

impl From<sonora_resolver::ResolveError> for AppError {
    fn from(e: sonora_resolver::ResolveError) -> Self {
        use sonora_resolver::ResolveError as R;
        let code = match e {
            R::Network(_) => ErrorCode::Network,
            R::Unplayable(_) => ErrorCode::NotFound,
            _ => ErrorCode::Internal,
        };
        Self::new(code, e.to_string())
    }
}

impl From<tauri::Error> for AppError {
    fn from(e: tauri::Error) -> Self {
        Self::internal(e.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
