//! Finding, following and ending a game's processes. Games often start through a stub that hands over to
//! another process, so "the game" is the launched process, its descendants, and anything of the same name.

use crate::platform::process::{exe_stem, kill, Process, Snapshot};
use crate::platform::{shell, windowing};
use cartridge_core::winutil::{registry_dword, HKEY_CURRENT_USER};
use cartridge_core::scanning::STEAM_KEY;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;

/// A game that swaps processes gets this long to do so, checked closely.
const HANDOVER: Duration = Duration::from_secs(12);
const STEAM_START_CHECKS: u32 = 90;

#[derive(Clone)]
pub struct GameProcess {
    root: Arc<Process>,
    /// Exe name without extension; empty when it isn't known.
    stem: String,
}

impl GameProcess {
    pub fn new(process: Process, path: &str) -> Self {
        let stem = if shell::is_shell_target(path) { String::new() } else { exe_stem(path) };
        Self { root: Arc::new(process), stem }
    }

    fn pids(&self) -> Vec<u32> {
        let snapshot = Snapshot::take();
        let mut pids = snapshot.tree(self.root.pid);
        for pid in snapshot.named(&self.stem) {
            if !pids.contains(&pid) {
                pids.push(pid);
            }
        }
        pids
    }

    pub fn window(&self) -> Option<HWND> {
        windowing::main_window(&self.pids())
    }

    pub fn kill(&self) {
        // Twice, for anything started while the first round was under way.
        for _ in 0..2 {
            self.pids().into_iter().for_each(kill);
        }
    }

    /// Blocks until the game is really over.
    pub fn wait(&self) {
        self.root.wait();
        let handed_over = Instant::now();
        while !self.pids().is_empty() {
            let fast = handed_over.elapsed() < HANDOVER;
            std::thread::sleep(Duration::from_secs(if fast { 1 } else { 5 }));
        }
    }

    /// Blocks until the game shows a window, ends, or `limit` passes.
    pub fn wait_for_window(&self, limit: Duration) {
        let started = Instant::now();
        while started.elapsed() < limit && !self.root.has_exited() && self.window().is_none() {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

/// Steam starts the game itself, so its process has to be found: the first child of Steam that isn't one
/// of its own helpers, once Steam says the game is running. Blocks for up to a minute and a half.
pub fn find_steam_game(app_id: u32, cancelled: impl Fn() -> bool) -> Option<GameProcess> {
    for _ in 0..STEAM_START_CHECKS {
        std::thread::sleep(Duration::from_secs(1));
        if cancelled() {
            return None;
        }
        if registry_dword(HKEY_CURRENT_USER, STEAM_KEY, "RunningAppID") != Some(app_id) {
            continue;
        }
        let snapshot = Snapshot::take();
        for steam in snapshot.named("steam") {
            for pid in snapshot.tree(steam) {
                let Some(stem) = snapshot.stem(pid).filter(|stem| !is_steam_helper(stem)) else { continue };
                if let Some(process) = Process::open(pid) {
                    return Some(GameProcess { root: Arc::new(process), stem: stem.to_owned() });
                }
            }
        }
    }
    None
}

fn is_steam_helper(stem: &str) -> bool {
    let stem = stem.to_ascii_lowercase();
    ["steam", "gameoverlay", "crashhandler"].iter().any(|prefix| stem.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_a_game_that_hands_over_to_another_process() {
        // `start /b` leaves a grandchild behind when cmd exits, like a launcher stub.
        let child = std::process::Command::new("cmd")
            .args(["/c", "start /b ping -n 3 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let game = GameProcess::new(Process::open(child.id()).unwrap(), r"C:\x\no-such-game-name.exe");
        let started = Instant::now();
        game.wait();
        assert!(started.elapsed() > Duration::from_millis(1500), "{:?}", started.elapsed());
        assert!(game.window().is_none());
    }

    #[test]
    fn kills_the_whole_tree() {
        let child = std::process::Command::new("cmd").args(["/c", "ping -n 30 127.0.0.1 >nul"]).spawn().unwrap();
        let game = GameProcess::new(Process::open(child.id()).unwrap(), "steam://rungameid/1");
        std::thread::sleep(Duration::from_millis(300));
        assert!(game.pids().len() >= 2);
        let started = Instant::now();
        game.kill();
        game.wait();
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn ignores_steam_itself() {
        assert!(is_steam_helper("steamwebhelper") && is_steam_helper("GameOverlayUI") && is_steam_helper("CrashHandler64"));
        assert!(!is_steam_helper("hl2"));
    }
}
