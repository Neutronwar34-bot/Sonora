//! Performance marks and the `--perf-probe` mode (see docs/03-rendimiento.md).
//!
//! The probe starts the app normally, waits for `app_ready`, measures idle CPU
//! between 15 s and 30 s after start and RAM at 30 s (sum of Sonora and all its
//! descendant processes, i.e. the WebView), writes a JSON report and exits.

mod memory;
pub mod soak;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tauri::AppHandle;

static START: OnceLock<Instant> = OnceLock::new();
static WINDOW_CREATED: OnceLock<Duration> = OnceLock::new();
static APP_READY: OnceLock<Duration> = OnceLock::new();

const CPU_WINDOW_START: Duration = Duration::from_secs(15);
const MEASURE_AT: Duration = Duration::from_secs(30);
const READY_TIMEOUT: Duration = Duration::from_secs(60);
const MB: f64 = 1024.0 * 1024.0;

/// Must be the first thing `main` does. Time spent by the OS loader before
/// `main` is not included.
pub fn mark_process_start() {
    START.get_or_init(Instant::now);
}

fn since_start() -> Duration {
    START.get_or_init(Instant::now).elapsed()
}

/// Startup time until the first `app_ready`, once known.
pub fn startup_ms() -> Option<u64> {
    APP_READY.get().map(|d| d.as_millis() as u64)
}

pub fn mark_window_created() {
    WINDOW_CREATED.get_or_init(since_start);
}

/// Records the first `app_ready`; returns the elapsed time when it is the first call.
pub fn mark_app_ready() -> Option<Duration> {
    let mut first = false;
    let d = *APP_READY.get_or_init(|| {
        first = true;
        since_start()
    });
    first.then_some(d)
}

/// Parses `--perf-probe [--perf-report <path>]` from the command line.
pub fn probe_report_path() -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == "--perf-probe") {
        return None;
    }
    let path = args
        .iter()
        .position(|a| a == "--perf-report")
        .and_then(|i| args.get(i + 1))
        .map_or_else(|| PathBuf::from("perf-report.json"), PathBuf::from);
    Some(path)
}

#[derive(Serialize)]
struct ProcessMem {
    pid: u32,
    name: String,
    /// Private memory (see `memory.rs`); RSS when the platform can't report it.
    mb: f64,
    /// Working set / RSS, including pages shared with other processes.
    rss_mb: f64,
}

#[derive(Serialize)]
struct Report {
    version: &'static str,
    os: &'static str,
    cpus: usize,
    window_created_ms: Option<u64>,
    startup_ms: Option<u64>,
    /// Sum of private memory across the process tree (the budgeted figure).
    ram_mb: f64,
    /// Sum of working sets; overcounts shared libraries, informational only.
    ram_rss_sum_mb: f64,
    processes: Vec<ProcessMem>,
    /// Idle CPU as a percentage of the whole machine (all cores).
    cpu_idle_percent: f64,
    /// Same, as a percentage of one core.
    cpu_idle_percent_one_core: f64,
    cpu_window_s: f64,
}

/// Our process plus every descendant (WebView2/WebKit helpers).
fn process_tree(sys: &System, root: Pid) -> Vec<Pid> {
    let mut tree = vec![root];
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        for (pid, p) in sys.processes() {
            if p.parent() == Some(parent) && !tree.contains(pid) {
                tree.push(*pid);
            }
        }
        i += 1;
    }
    tree
}

fn cpu_time_ms(sys: &System, pids: &[Pid]) -> u64 {
    pids.iter()
        .filter_map(|p| sys.process(*p))
        .map(|p| p.accumulated_cpu_time())
        .sum()
}

fn refresh(sys: &mut System) {
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_memory().with_cpu(),
    );
}

fn sleep_until(t: Duration) {
    let now = since_start();
    if t > now {
        std::thread::sleep(t - now);
    }
}

fn measure() -> Report {
    let root = Pid::from_u32(std::process::id());
    let mut sys = System::new();

    sleep_until(CPU_WINDOW_START);
    refresh(&mut sys);
    let cpu_start = cpu_time_ms(&sys, &process_tree(&sys, root));
    let t0 = Instant::now();

    sleep_until(MEASURE_AT);
    refresh(&mut sys);
    let tree = process_tree(&sys, root);
    let cpu_end = cpu_time_ms(&sys, &tree);
    let window = t0.elapsed().as_secs_f64();

    let processes: Vec<ProcessMem> = tree
        .iter()
        .filter_map(|pid| sys.process(*pid))
        .map(|p| {
            let rss = p.memory() as f64 / MB;
            ProcessMem {
                pid: p.pid().as_u32(),
                name: p.name().to_string_lossy().into_owned(),
                mb: memory::private_bytes(p.pid().as_u32()).map_or(rss, |b| b as f64 / MB),
                rss_mb: rss,
            }
        })
        .collect();
    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
    let one_core = cpu_end.saturating_sub(cpu_start) as f64 / (window * 1000.0) * 100.0;

    Report {
        version: env!("CARGO_PKG_VERSION"),
        os: std::env::consts::OS,
        cpus,
        window_created_ms: WINDOW_CREATED.get().map(|d| d.as_millis() as u64),
        startup_ms: APP_READY.get().map(|d| d.as_millis() as u64),
        ram_mb: processes.iter().map(|p| p.mb).sum(),
        ram_rss_sum_mb: processes.iter().map(|p| p.rss_mb).sum(),
        processes,
        cpu_idle_percent: one_core / cpus as f64,
        cpu_idle_percent_one_core: one_core,
        cpu_window_s: window,
    }
}

/// Runs the probe on a background thread and exits the app when done.
pub fn start_probe(app: AppHandle, report: PathBuf) {
    std::thread::spawn(move || {
        let deadline = Instant::now() + READY_TIMEOUT;
        while APP_READY.get().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let result = serde_json::to_string_pretty(&measure())
            .map_err(|e| e.to_string())
            .and_then(|json| std::fs::write(&report, json).map_err(|e| e.to_string()));
        let code = match result {
            Ok(()) => {
                tracing::info!(path = %report.display(), "perf report written");
                0
            }
            Err(e) => {
                tracing::error!("cannot write perf report: {e}");
                1
            }
        };
        app.exit(code);
    });
}
