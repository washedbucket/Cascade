//! Keeping the computer awake during long work (Windows only; elsewhere it does nothing).

#[cfg(windows)]
pub fn stay_awake(on: bool) {
    use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    unsafe {
        SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS });
    }
}

#[cfg(not(windows))]
pub fn stay_awake(_on: bool) {}
