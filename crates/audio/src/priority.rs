//! Thread priority for the audio threads. On a busy PC (an IDE, a browser
//! and a slow disk) a normal-priority decoder can be starved long enough to
//! empty the ring buffer, which the user hears as stutter. On Windows the
//! threads join the multimedia class scheduler ("Audio" task, as players and
//! DAWs do) and get a raised priority; elsewhere this is a no-op.

/// Raises the current thread's scheduling priority for audio work. Keep the
/// returned guard alive for the thread's lifetime.
pub fn raise_current_thread() -> Guard {
    imp::raise()
}

pub struct Guard {
    #[cfg(windows)]
    task: windows_sys::Win32::Foundation::HANDLE,
}

// Win32 calls need `unsafe`; each block states why it is sound.
#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use windows_sys::Win32::System::Threading::{
        AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, GetCurrentThread,
        SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    };

    use super::Guard;

    pub fn raise() -> Guard {
        let name: Vec<u16> = "Audio".encode_utf16().chain(std::iter::once(0)).collect();
        let mut index = 0u32;
        // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the
        // call, `index` is a valid out pointer, and the pseudo-handle of the
        // current thread is always valid.
        let task = unsafe {
            let task = AvSetMmThreadCharacteristicsW(name.as_ptr(), &mut index);
            if SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) == 0 {
                tracing::debug!("could not raise the audio thread priority");
            }
            task
        };
        if task.is_null() {
            tracing::debug!("multimedia scheduler unavailable for the audio thread");
        }
        Guard { task }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            if !self.task.is_null() {
                // SAFETY: the handle came from AvSetMmThreadCharacteristicsW on
                // this same thread and is reverted exactly once.
                unsafe {
                    AvRevertMmThreadCharacteristics(self.task);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Guard;

    pub fn raise() -> Guard {
        Guard {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn raising_is_harmless_on_any_thread() {
        std::thread::spawn(|| {
            let _guard = super::raise_current_thread();
        })
        .join()
        .unwrap();
    }
}
