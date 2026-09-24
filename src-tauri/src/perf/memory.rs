//! Per-process private memory, the figure the OS task manager reports.
//!
//! Summing working sets/RSS over the WebView's helper processes counts shared
//! pages (the Chromium/WebKit libraries) once per process, which inflates the
//! total several times over. Budgets therefore use private memory:
//! - Windows: private working set (non-shared resident pages, Task Manager's "Memory"),
//!   counted with `QueryWorkingSet` because `PrivateWorkingSetSize` is 0 before Windows 11.
//! - Linux: proportional set size (PSS) from `/proc/<pid>/smaps_rollup`.
//! - macOS: not implemented yet; returns `None` and callers fall back to RSS.

#[cfg(windows)]
#[allow(unsafe_code)]
pub fn private_bytes(pid: u32) -> Option<u64> {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_BAD_LENGTH, GetLastError};
    use windows_sys::Win32::System::ProcessStatus::QueryWorkingSet;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };

    // Windows pages are 4 KiB on x64 and ARM64.
    const PAGE: u64 = 4096;
    // Bit 8 of a PSAPI_WORKING_SET_BLOCK: the page is shared with other processes.
    const SHARED: usize = 1 << 8;

    // SAFETY: OpenProcess has no preconditions; a null handle is checked below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if handle.is_null() {
        return None;
    }
    // Buffer layout: [NumberOfEntries, block0, block1, ...] (PSAPI_WORKING_SET_INFORMATION).
    let mut buf: Vec<usize> = vec![0; 64 * 1024];
    let result = loop {
        let Ok(bytes) = u32::try_from(buf.len() * size_of::<usize>()) else {
            break None;
        };
        // SAFETY: `buf` is a writable, usize-aligned buffer of `bytes` bytes, which is the
        // layout QueryWorkingSet expects; `handle` is a valid process handle.
        let ok = unsafe { QueryWorkingSet(handle, buf.as_mut_ptr().cast(), bytes) };
        if ok != 0 {
            let entries = buf[0].min(buf.len() - 1);
            let private = buf[1..=entries].iter().filter(|b| *b & SHARED == 0).count();
            break Some(private as u64 * PAGE);
        }
        // SAFETY: GetLastError has no preconditions.
        if unsafe { GetLastError() } != ERROR_BAD_LENGTH || buf.len() > 64 * 1024 * 1024 {
            break None;
        }
        // The working set grew; buf[0] holds the required entry count.
        buf = vec![0; buf[0].max(buf.len()) + 4096];
    };
    // SAFETY: `handle` came from OpenProcess and is closed exactly once.
    unsafe { CloseHandle(handle) };
    result
}

#[cfg(target_os = "linux")]
pub fn private_bytes(pid: u32) -> Option<u64> {
    let rollup = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
    let kb: u64 = rollup
        .lines()
        .find_map(|l| l.strip_prefix("Pss:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kb * 1024)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn private_bytes(_pid: u32) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn reads_own_private_memory() {
        let bytes = super::private_bytes(std::process::id()).unwrap();
        assert!(bytes > 1024 * 1024);
    }
}
