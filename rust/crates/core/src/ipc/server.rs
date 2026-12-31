use super::{dispatch, framing, PipeRequest, PipeResponse};
use crate::winutil::SecurityDescriptor;
use std::fs::{File, OpenOptions};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::{GetLastError, ERROR_PIPE_CONNECTED, HANDLE};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};

/// Read and write for Authenticated Users only, which shuts out anonymous and guest logons. The mask is
/// FILE_GENERIC_READ | FILE_GENERIC_WRITE without the right to create further instances of the pipe.
const PIPE_SDDL: &str = "D:(A;;0x12019b;;;AU)";

/// Serves requests one at a time on a background thread until dropped.
pub struct PipeServer {
    path: String,
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl PipeServer {
    pub fn start(pipe_name: &str, handler: impl Fn(PipeRequest) -> PipeResponse + Send + 'static) -> Self {
        let path = format!(r"\\.\pipe\{pipe_name}");
        let stopping = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let (path, stopping) = (path.clone(), stopping.clone());
            move || serve(&path, &stopping, handler)
        });
        Self { path, stopping, thread: Some(thread) }
    }
}

impl Drop for PipeServer {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        let Some(thread) = self.thread.take() else { return };
        // The thread is normally parked waiting for a client, so be that client until it notices.
        for _ in 0..100 {
            if thread.is_finished() {
                let _ = thread.join();
                return;
            }
            let _ = OpenOptions::new().read(true).write(true).open(&self.path);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn serve(path: &str, stopping: &AtomicBool, handler: impl Fn(PipeRequest) -> PipeResponse) {
    while !stopping.load(Ordering::SeqCst) {
        let Ok(mut pipe) = create_instance(path) else {
            // Someone else owns the name right now. Keep trying quietly rather than spinning.
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        let handle = HANDLE(pipe.as_raw_handle());
        let connected =
            unsafe { ConnectNamedPipe(handle, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED };
        if !connected || stopping.load(Ordering::SeqCst) {
            continue;
        }
        if let Some(json) = framing::read_message(&mut pipe) {
            let response = dispatch(&json, &handler);
            if let Ok(json) = serde_json::to_string(&response) {
                if framing::write_message(&mut pipe, &json).is_ok() {
                    // Wait for the client to read it. Closing first would throw the reply away.
                    let _ = unsafe { FlushFileBuffers(handle) };
                }
            }
        }
        let _ = unsafe { DisconnectNamedPipe(handle) };
    }
}

fn create_instance(path: &str) -> windows::core::Result<File> {
    let descriptor = SecurityDescriptor::from_sddl(PIPE_SDDL)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.as_ptr(),
        bInheritHandle: false.into(),
    };
    unsafe {
        let handle = CreateNamedPipeW(
            &HSTRING::from(path),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            Some(&attributes),
        );
        if handle.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        Ok(File::from_raw_handle(handle.0))
    }
}
