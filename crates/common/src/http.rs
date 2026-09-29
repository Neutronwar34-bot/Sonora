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
    Ok(with_roots(reqwest::Client::builder())
        .user_agent(USER_AGENT)
        .timeout(DEFAULT_TIMEOUT)
        .connect_timeout(Duration::from_secs(5))
        .pool_idle_timeout(Duration::from_secs(90))
        .gzip(true)
        .brotli(true)
        .build()?)
}

/// A client with reqwest's defaults (in place of `reqwest::Client::new()`,
/// which fails on Android: see [`with_roots`]).
pub fn client() -> reqwest::Client {
    with_roots(reqwest::Client::builder())
        .build()
        .unwrap_or_default()
}

/// Every client must go through this. On Android, reqwest's default verifier
/// asks the OS through JNI and panics because that bridge is never set up;
/// there the client trusts the bundled Mozilla roots instead.
pub fn with_roots(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    #[cfg(target_os = "android")]
    let builder = builder.tls_certs_only(root_certs());
    builder
}

/// The bundled root certificates (Android only).
#[cfg(target_os = "android")]
pub fn root_certs() -> Vec<reqwest::Certificate> {
    webpki_root_certs::TLS_SERVER_ROOT_CERTS
        .iter()
        .filter_map(|c| reqwest::Certificate::from_der(c.as_ref()).ok())
        .collect()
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
