//! Route health: a client that fails 5 times in a row is skipped for 1 h; when
//! every client is failing the fast path is disabled for 24 h. Also keeps a
//! moving average of each route's latency for diagnostics.

use std::collections::HashMap;
use std::time::Duration;

use serde::Serialize;
use specta::Type;

pub const FAILS_BEFORE_SKIP: u32 = 5;
pub const CLIENT_COOLDOWN: Duration = Duration::from_secs(3600);
pub const FAST_PATH_COOLDOWN: Duration = Duration::from_secs(24 * 3600);
const EMA_ALPHA: f64 = 0.2;

/// Monotonic time source in seconds, injectable for tests.
pub trait Clock: Send + Sync {
    fn now_s(&self) -> u64;
}

pub struct SystemClock(std::time::Instant);

impl Default for SystemClock {
    fn default() -> Self {
        Self(std::time::Instant::now())
    }
}

impl Clock for SystemClock {
    fn now_s(&self) -> u64 {
        self.0.elapsed().as_secs()
    }
}

#[derive(Debug, Default, Clone)]
struct ClientHealth {
    consecutive_failures: u32,
    skip_until: u64,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct RouteStats {
    pub route: String,
    /// Exponential moving average of successful resolutions (ms).
    pub avg_ms: Option<f64>,
    pub successes: u32,
    pub failures: u32,
    pub skipped: bool,
}

#[derive(Default)]
pub struct Health {
    clients: HashMap<String, ClientHealth>,
    fast_path_off_until: u64,
    stats: HashMap<String, RouteStats>,
}

impl Health {
    pub fn fast_path_enabled(&self, now: u64) -> bool {
        now >= self.fast_path_off_until
    }

    pub fn client_usable(&self, name: &str, now: u64) -> bool {
        self.clients.get(name).is_none_or(|h| now >= h.skip_until)
    }

    fn stats_mut(&mut self, route: &str) -> &mut RouteStats {
        self.stats
            .entry(route.to_owned())
            .or_insert_with(|| RouteStats {
                route: route.to_owned(),
                avg_ms: None,
                successes: 0,
                failures: 0,
                skipped: false,
            })
    }

    pub fn record_success(&mut self, route: &str, latency: Duration) {
        if let Some(h) = self.clients.get_mut(route) {
            h.consecutive_failures = 0;
        }
        let ms = latency.as_secs_f64() * 1000.0;
        let s = self.stats_mut(route);
        s.successes += 1;
        s.avg_ms = Some(s.avg_ms.map_or(ms, |avg| avg + EMA_ALPHA * (ms - avg)));
    }

    /// Records a client failure. `clients` is the full list, to detect "all failing".
    pub fn record_client_failure(&mut self, name: &str, clients: &[String], now: u64) {
        self.stats_mut(name).failures += 1;
        let h = self.clients.entry(name.to_owned()).or_default();
        h.consecutive_failures += 1;
        if h.consecutive_failures >= FAILS_BEFORE_SKIP {
            h.skip_until = now + CLIENT_COOLDOWN.as_secs();
            h.consecutive_failures = 0;
            tracing::warn!(
                client = name,
                "innertube client skipped for 1 h after repeated failures"
            );
        }
        if !clients.is_empty() && clients.iter().all(|c| !self.client_usable(c, now)) {
            self.fast_path_off_until = now + FAST_PATH_COOLDOWN.as_secs();
            tracing::warn!("all innertube clients failing: fast path disabled for 24 h");
        }
    }

    pub fn record_route_failure(&mut self, route: &str) {
        self.stats_mut(route).failures += 1;
    }

    pub fn snapshot(&self, now: u64) -> Vec<RouteStats> {
        let mut v: Vec<RouteStats> = self
            .stats
            .values()
            .cloned()
            .map(|mut s| {
                s.skipped = !self.client_usable(&s.route, now);
                s
            })
            .collect();
        v.sort_by(|a, b| a.route.cmp(&b.route));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        vec!["a".into(), "b".into()]
    }

    #[test]
    fn client_skipped_after_five_failures_then_recovers() {
        let mut h = Health::default();
        for _ in 0..4 {
            h.record_client_failure("a", &names(), 100);
        }
        assert!(h.client_usable("a", 100));
        h.record_client_failure("a", &names(), 100);
        assert!(!h.client_usable("a", 100));
        assert!(h.client_usable("a", 100 + 3600));
        assert!(h.fast_path_enabled(100), "b still usable");
    }

    #[test]
    fn success_resets_the_streak() {
        let mut h = Health::default();
        for _ in 0..4 {
            h.record_client_failure("a", &names(), 0);
        }
        h.record_success("a", Duration::from_millis(300));
        for _ in 0..4 {
            h.record_client_failure("a", &names(), 0);
        }
        assert!(h.client_usable("a", 0));
    }

    #[test]
    fn all_clients_failing_disables_fast_path_for_a_day() {
        let mut h = Health::default();
        for _ in 0..5 {
            h.record_client_failure("a", &names(), 10);
            h.record_client_failure("b", &names(), 10);
        }
        assert!(!h.fast_path_enabled(10));
        assert!(!h.fast_path_enabled(10 + 24 * 3600 - 1));
        assert!(h.fast_path_enabled(10 + 24 * 3600));
    }

    #[test]
    fn latency_moving_average() {
        let mut h = Health::default();
        h.record_success("yt-dlp", Duration::from_millis(1000));
        h.record_success("yt-dlp", Duration::from_millis(2000));
        let s = &h.snapshot(0)[0];
        assert_eq!(s.successes, 2);
        assert!((s.avg_ms.unwrap() - 1200.0).abs() < 1e-6);
    }
}
