//! The Windows side of [`crate::ended`]: a handle on the watched process, and the Application
//! log read from its newest record back.

use std::ptr::null;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::EventLog::{CloseEventLog, EVENTLOG_SEQUENTIAL_READ, OpenEventLogW, ReadEventLogW};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

use crate::ended::{Fault, Found, fault_in_records};

/// `EVENTLOG_BACKWARDS_READ`: from the newest record back.
const BACKWARDS: u32 = 0x0008;
/// How much of the log is read at a time, and how many times at the most: the crash's record is
/// among the newest few.
const CHUNK: usize = 64 * 1024;
const CHUNKS: usize = 4;

/// A handle on a process that may only be waited for and asked how it ended.
pub struct Process(HANDLE);

// SAFETY: a process handle may be used from any thread; this one is only waited on and closed.
unsafe impl Send for Process {}

impl Process {
    pub fn open(pid: u32) -> Option<Process> {
        // SAFETY: OpenProcess takes plain values and answers null when the process is gone or may
        // not be opened. FALSE: the handle is not inherited by anything this program starts.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!handle.is_null()).then_some(Process(handle))
    }

    pub fn ended_with(&self, timeout_ms: u32) -> Option<u32> {
        // SAFETY: the handle is open for as long as `self` lives.
        if unsafe { WaitForSingleObject(self.0, timeout_ms) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0u32;
        // SAFETY: the handle is open, and `code` is valid for the call to fill in.
        (unsafe { GetExitCodeProcess(self.0, &mut code) } != 0).then_some(code)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle is ours, and closed once.
        unsafe { CloseHandle(self.0) };
    }
}

pub fn application_error(pid: u32, program: &str, not_before: u64) -> Option<Fault> {
    let name = super::wide("Application");
    // SAFETY: a null server is this computer; `name` is NUL-terminated and outlives the call.
    let log = unsafe { OpenEventLogW(null(), name.as_ptr()) };
    if log.is_null() {
        return None;
    }
    let mut found = None;
    let mut buffer = vec![0u8; CHUNK];
    for _ in 0..CHUNKS {
        let (mut read, mut needed) = (0u32, 0u32);
        // SAFETY: the log is open; the buffer is valid for `CHUNK` bytes, and the two counts are
        // valid for the call to fill in. Only whole records are written into the buffer.
        let ok = unsafe {
            ReadEventLogW(
                log,
                EVENTLOG_SEQUENTIAL_READ | BACKWARDS,
                0,
                buffer.as_mut_ptr().cast(),
                CHUNK as u32,
                &mut read,
                &mut needed,
            )
        };
        if ok == 0 || read == 0 {
            break;
        }
        match fault_in_records(&buffer[..(read as usize).min(CHUNK)], pid, program, not_before) {
            Found::NotHere => {}
            Found::Fault(fault) => {
                found = Some(fault);
                break;
            }
            Found::TooOld => break,
        }
    }
    // SAFETY: the log is ours, and closed once.
    unsafe { CloseEventLog(log) };
    found
}
