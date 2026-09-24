//! `tracing` setup: daily-rotated log files plus stderr in debug builds.

use std::path::Path;

pub use tracing_appender::non_blocking::WorkerGuard as Guard;
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

use crate::{Error, Result};

const MAX_LOG_FILES: usize = 7;

/// Initializes global logging. Keep the returned guard alive for the whole
/// process so buffered lines are flushed on exit.
pub fn init(log_dir: &Path) -> Result<Guard> {
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("sonora")
        .filename_suffix("log")
        .max_log_files(MAX_LOG_FILES)
        .build(log_dir)
        .map_err(|e| Error::Logging(e.to_string()))?;
    let (writer, guard) = tracing_appender::non_blocking(appender);

    let filter = EnvFilter::try_from_env("SONORA_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,sonora=debug"));

    let file_layer = fmt::layer().with_writer(writer).with_ansi(false);
    let stderr_layer = cfg!(debug_assertions).then(|| fmt::layer().with_writer(std::io::stderr));

    tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stderr_layer)
        .try_init()
        .map_err(|e| Error::Logging(e.to_string()))?;
    Ok(guard)
}
