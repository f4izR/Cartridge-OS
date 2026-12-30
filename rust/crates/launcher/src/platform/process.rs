use std::collections::HashMap;
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessId, OpenProcess, TerminateProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE,
};

/// An open process handle. Holding it keeps the pid from being reused.
#[derive(Debug)]
pub struct Process {
    handle: HANDLE,
    pub pid: u32,
}

// Process handles are valid from any thread.
unsafe impl Send for Process {}
unsafe impl Sync for Process {}

impl Process {
    /// Takes ownership of `handle`. `None` for a null handle.
    pub fn from_handle(handle: HANDLE) -> Option<Self> {
        if handle.is_invalid() {
            return None;
        }
        let pid = unsafe { GetProcessId(handle) };
        Some(Self { handle, pid })
    }

    pub fn open(pid: u32) -> Option<Self> {
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.ok()?;
        Some(Self { handle, pid })
    }

    pub fn has_exited(&self) -> bool {
        unsafe { WaitForSingleObject(self.handle, 0) == WAIT_OBJECT_0 }
    }

    pub fn wait(&self) {
        unsafe { WaitForSingleObject(self.handle, INFINITE) };
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

struct Entry {
    parent: u32,
    /// Exe file name without extension.
    stem: String,
}

/// Every process running at one moment.
pub struct Snapshot(HashMap<u32, Entry>);

impl Snapshot {
    pub fn take() -> Self {
        let mut entries = HashMap::new();
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Self(entries) };
            let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
            while more {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                entries.insert(
                    entry.th32ProcessID,
                    Entry { parent: entry.th32ParentProcessID, stem: exe_stem(&name) },
                );
                more = Process32NextW(snapshot, &mut entry).is_ok();
            }
            let _ = CloseHandle(snapshot);
        }
        Self(entries)
    }

    /// `root` (if it still runs) and every process descended from it, even when `root` itself is gone.
    /// Many games start through a stub that exits at once.
    pub fn tree(&self, root: u32) -> Vec<u32> {
        let mut pids: Vec<u32> = self.0.keys().copied().filter(|&pid| self.descends_from(pid, root)).collect();
        if self.0.contains_key(&root) {
            pids.insert(0, root);
        }
        pids
    }

    fn descends_from(&self, pid: u32, root: u32) -> bool {
        // Pid 0 is the idle process and its own parent. The hop limit covers cycles made by pid reuse.
        let mut current = pid;
        for _ in 0..32 {
            match self.0.get(&current) {
                Some(entry) if root != 0 && entry.parent == root && current != root => return true,
                Some(entry) if entry.parent != current => current = entry.parent,
                _ => return false,
            }
        }
        false
    }

    pub fn named(&self, stem: &str) -> Vec<u32> {
        if stem.is_empty() {
            return Vec::new();
        }
        self.0.iter().filter(|(_, e)| e.stem.eq_ignore_ascii_case(stem)).map(|(&pid, _)| pid).collect()
    }

    pub fn stem(&self, pid: u32) -> Option<&str> {
        self.0.get(&pid).map(|e| e.stem.as_str())
    }
}

/// `C:\Games\Foo.exe` → `Foo`.
pub fn exe_stem(path: &str) -> String {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn kill(pid: u32) {
    if pid == 0 || pid == std::process::id() {
        return;
    }
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(handle, 1);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(entries: &[(u32, u32, &str)]) -> Snapshot {
        Snapshot(entries.iter().map(|&(pid, parent, stem)| (pid, Entry { parent, stem: stem.into() })).collect())
    }

    #[test]
    fn follows_a_tree_whose_root_exited() {
        let s = snapshot(&[(0, 0, "Idle"), (20, 10, "game"), (30, 20, "helper"), (40, 1, "other")]);
        let mut tree = s.tree(10);
        tree.sort();
        assert_eq!(tree, [20, 30]);
        assert_eq!(s.tree(40), [40]);
        assert!(s.tree(99).is_empty());
        assert!(s.tree(0).iter().all(|&pid| pid == 0), "pid 0 must never match the whole system");
        assert_eq!(s.named("GAME"), [20]);
        assert!(s.named("").is_empty());
    }

    #[test]
    fn survives_parent_cycles() {
        let s = snapshot(&[(1, 2, "a"), (2, 1, "b")]);
        assert_eq!(s.tree(7), Vec::<u32>::new());
    }

    #[test]
    fn sees_and_waits_for_a_real_child() {
        let mut child = std::process::Command::new("cmd").args(["/c", "ping -n 3 127.0.0.1 >nul"]).spawn().unwrap();
        let process = Process::open(child.id()).unwrap();
        assert!(!process.has_exited());
        assert!(Snapshot::take().tree(std::process::id()).contains(&child.id()));
        for pid in Snapshot::take().tree(child.id()) {
            kill(pid);
        }
        process.wait();
        assert!(process.has_exited());
        child.wait().unwrap();
    }
}
