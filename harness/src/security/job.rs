//! Windows job objects: memory, process count, CPU rate and interface limits for the sandbox.

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub memory_mb: u64,
    pub cpu_percent: u32,
    pub processes: u32,
    pub clipboard: bool,
    pub calls_per_minute: u32,
    pub timeout_seconds: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory_mb: 1024,
            cpu_percent: 50,
            processes: 16,
            clipboard: false,
            calls_per_minute: 120,
            timeout_seconds: 120,
        }
    }
}

impl Limits {
    pub fn clamped(self) -> Self {
        Self {
            memory_mb: self.memory_mb.clamp(64, 1 << 20),
            cpu_percent: self.cpu_percent.clamp(1, 100),
            processes: self.processes.clamp(1, 1024),
            clipboard: self.clipboard,
            calls_per_minute: self.calls_per_minute.clamp(1, 10_000),
            timeout_seconds: self.timeout_seconds.clamp(5, 3600),
        }
    }
}

pub struct Job {
    #[cfg(windows)]
    handle: isize,
}

#[cfg(windows)]
mod ffi {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    pub struct BasicLimits {
        pub per_process_user_time: i64,
        pub per_job_user_time: i64,
        pub flags: u32,
        pub minimum_working_set: usize,
        pub maximum_working_set: usize,
        pub active_processes: u32,
        pub affinity: usize,
        pub priority_class: u32,
        pub scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct IoCounters {
        pub counts: [u64; 6],
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct ExtendedLimits {
        pub basic: BasicLimits,
        pub io: IoCounters,
        pub process_memory: usize,
        pub job_memory: usize,
        pub peak_process_memory: usize,
        pub peak_job_memory: usize,
    }

    #[repr(C)]
    pub struct CpuRate {
        pub flags: u32,
        pub rate: u32,
    }

    #[repr(C)]
    pub struct UiRestrictions {
        pub class: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> isize;
        pub fn SetInformationJobObject(job: isize, class: i32, info: *const c_void, length: u32) -> i32;
        pub fn AssignProcessToJobObject(job: isize, process: isize) -> i32;
        pub fn CloseHandle(handle: isize) -> i32;
    }
}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            ffi::CloseHandle(self.handle);
        }
    }
}

#[cfg(windows)]
pub fn contain(process: std::os::windows::io::RawHandle, limits: Limits) -> Result<Job> {
    use std::ffi::c_void;
    use std::mem::size_of;
    let limits = limits.clamped();
    unsafe {
        let handle = ffi::CreateJobObjectW(std::ptr::null(), std::ptr::null());
        anyhow::ensure!(handle != 0, "Windows refused to create a job object");
        let job = Job { handle };
        let mut extended = ffi::ExtendedLimits::default();
        extended.basic.flags = 0x0008 | 0x0020 | 0x0200 | 0x0400 | 0x2000;
        extended.basic.active_processes = limits.processes;
        extended.basic.priority_class = 0x4000;
        extended.job_memory = (limits.memory_mb as usize).saturating_mul(1024 * 1024);
        anyhow::ensure!(
            ffi::SetInformationJobObject(
                handle,
                9,
                &extended as *const _ as *const c_void,
                size_of::<ffi::ExtendedLimits>() as u32
            ) != 0,
            "Windows refused the memory and process limits"
        );
        if limits.cpu_percent < 100 {
            let rate = ffi::CpuRate { flags: 0x1 | 0x4, rate: limits.cpu_percent * 100 };
            ffi::SetInformationJobObject(
                handle,
                15,
                &rate as *const _ as *const c_void,
                size_of::<ffi::CpuRate>() as u32,
            );
        }
        let mut ui = 0x01 | 0x08 | 0x10 | 0x20 | 0x40 | 0x80;
        if !limits.clipboard {
            ui |= 0x02 | 0x04;
        }
        let restrictions = ffi::UiRestrictions { class: ui };
        ffi::SetInformationJobObject(
            handle,
            4,
            &restrictions as *const _ as *const c_void,
            size_of::<ffi::UiRestrictions>() as u32,
        );
        anyhow::ensure!(
            ffi::AssignProcessToJobObject(handle, process as isize) != 0,
            "Windows refused to place the process in its job"
        );
        Ok(job)
    }
}

#[cfg(not(windows))]
pub fn contain(_process: u32, _limits: Limits) -> Result<Job> {
    Ok(Job {})
}

pub struct Meter {
    window: std::collections::VecDeque<std::time::Instant>,
    per_minute: u32,
}

impl Meter {
    pub fn new(per_minute: u32) -> Self {
        Self { window: std::collections::VecDeque::new(), per_minute: per_minute.max(1) }
    }

    pub fn admit(&mut self) -> bool {
        let now = std::time::Instant::now();
        while self.window.front().is_some_and(|t| now.duration_since(*t) > std::time::Duration::from_secs(60)) {
            self.window.pop_front();
        }
        if self.window.len() as u32 >= self.per_minute {
            return false;
        }
        self.window.push_back(now);
        true
    }
}
