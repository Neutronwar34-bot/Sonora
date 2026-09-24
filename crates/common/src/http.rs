//! A single shared HTTP client with keep-alive, compression and sane timeouts.

use std::sync::OnceLock;
use std::time::Duration;

use crate::Result;

/// Desktop browser user agent; YouTube serves different responses to unknown agents.
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(8);

static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

/// Builds a new client with Sonora's defaults. Prefer [`shared`] outside of tests.
pub fn build() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(DEFAULT_TIMEOUT)
        .connect_timeout(Duration::from_secs(5))
        .pool_idle_timeout(Duration::from_secs(90))
        .gzip(true)
        .brotli(true)
        .build()?)
}

/// Returns the process-wide client, building it on first use.
pub fn shared() -> Result<&'static reqwest::Client> {
    if let Some(c) = CLIENT.get() {
        return Ok(c);
    }
    let client = build()?;
    Ok(CLIENT.get_or_init(|| client))
}

#[cfg(test)]
mod tests {
    #[test]
    fn shared_client_is_reused() {
        let a = super::shared().unwrap() as *const _;
        let b = super::shared().unwrap() as *const _;
        assert_eq!(a, b);
    }
}
