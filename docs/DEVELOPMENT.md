# Developing Cartridge OS

Building, testing and the parts it is made of. For using the launcher, see the [README](../README.md).

## Tech Stack

| Layer | Technology |
|---|---|
| Language | Rust (2021 edition) |
| UI | egui on OpenGL, windows by winit |
| Windows APIs | The `windows` crate (XInput, WinRT, Win32) |
| Database | SQLite |
| IPC | Named Pipes |

---

## Architecture

Because a Windows service can't directly render a UI, Cartridge OS is split into cooperating components that talk over named pipes:

```text
Windows Boot
      │
      ▼
Windows Service
      │
      ├── Controller Manager
      ├── Input Mapper
      ├── Game Scanner
      ├── Configuration Manager
      └── IPC Server
                   │
                   ▼
Tray Application
                   │
                   ▼
Fullscreen Launcher UI
```

---

## Running & Testing

Requires Windows and a current stable Rust toolchain with the MSVC build tools.

```powershell
cd rust

# Run Cartridge OS (single process: tray core + launcher window; single-instance)
cargo run --release -p cartridge-launcher

# Run the background service in the console (hosts a named-pipe IPC server)
cargo run -p cartridge-service

# Run the automated tests
cargo test --workspace
```

The code is in `rust/crates`: `core` (library, settings, scanners, artwork, IPC), `launcher` and `service`. It reads the same `%LocalAppData%\CartridgeOS` files as the original. Set `CARTRIDGEOS_DATA_DIR` to another folder to try things out without touching your library; Discord Rich Presence stays off then.

The original C#/WPF version is still in `src/`, and the Rust build uses its `Assets` folder. [context.md](../context.md), [progress.md](../progress.md), [features.md](../features.md) and [production-readiness.md](../production-readiness.md) describe the C# version.

### Testing without a controller

The Launcher is controller-first, but every gamepad action has a keyboard equivalent for testing without hardware:

| Gamepad | Keyboard | Action |
|---|---|---|
| D-pad / left stick | Arrow keys | Navigate the game grid |
| A | Enter / Space | Launch the selected game |
| Y | Insert | Open the add-game flow (exe + artwork picker) |
| Right stick | — | Moves the real system mouse cursor (no keyboard equivalent — just use the mouse) |
| Right trigger | — | Left-click (no keyboard equivalent) |
| Guide / PS | — | Toggle the in-game overlay (Return to Cartridge OS / Quit Game) — controller-navigable once open, keyboard/mouse also work |
| — | Ctrl+Shift+O | Same as controller Guide/PS — toggles the overlay |
| Start | F4 | Opens the power menu: Exit to Desktop (closes the launcher window, tray keeps running), Shut Down Cartridge OS (full quit), Restart System, Turn Off System |

Mouse works normally (click tiles, click the header buttons).

### Self-checks

`cargo test --workspace` covers the scanners' parsers, the executable heuristics, artwork, navigation, mouse emulation, sound and IPC. A built launcher also answers these with exit code 0 or 1:

```powershell
CartridgeOS.Launcher.exe --self-check-sound   # the sound files exist and decode
CartridgeOS.Launcher.exe --self-check-ipc     # the named-pipe transport works
CartridgeOS.Launcher.exe --ipc-ping           # the background service is running and answers
```

### Notes

- The Launcher runs fullscreen, borderless, and topmost — this is intentional (console-dashboard UX), not a bug. The cursor is currently visible (hiding it is deferred until there's real input-mode detection — show on mouse move, hide on gamepad input).
- "Scan for Games" (header button) checks Steam, Epic, Riot, GOG, Ubisoft Connect, EA App, and Battle.net, adding anything not already in the list. Each source no-ops safely if that launcher isn't installed. Steam/Epic/Riot read documented manifest files and are fairly reliable; GOG/Ubisoft/EA/Battle.net fall back to scanning the Windows uninstall registry by publisher and guessing the main exe, since those four don't expose a documented manifest — expect more misses/false picks there than the other three. Xbox/Microsoft Store games aren't detected yet (different install mechanism — UWP/MSIX packages, not traditional installs).
- "Find More Games" (header button) looks for games not registered with any launcher at all — standalone executables (folder + exe guessing) plus Xbox app/PC Game Pass/Microsoft Store games (via `Get-AppxPackage`). Both are pure heuristics with no reliable "this is actually a game" signal, so results go through a confirmation dialog before anything's added, unlike "Scan for Games". Has no concept of a game's origin or license status; it finds game-shaped things, nothing more. Not tested against a real Xbox/Store install — no such install available during development.
- The 7 trusted launcher scanners also re-run automatically every 15 minutes in the background (never the heuristic standalone scanner) — no action needed, new installs show up on their own.
- Navigating the grid and launching a game play short sound effects. These are placeholder procedurally-generated tones (no real sound design exists yet) — replace `Assets/Sounds/*.wav` with real SFX whenever they're available; nothing else needs to change.
- The named-pipe transport (`Core/Ipc/`) is used for two independent things: `--ipc-ping`/the standalone Service's `Ping`/`GetGameCount` commands, and (separately, its own pipe name) single-instance signaling — a second launch of the Launcher signals the running instance to show itself rather than starting a duplicate. Scanning/controller logic still runs in the Launcher, not the Service — the Service's pipe exists as working infrastructure, not a full architecture migration yet (see context.md if you're picking that up).
- First run seeds a handful of placeholder games (no real executable) into `%LocalAppData%\CartridgeOS\games.db` so the grid/recent-row aren't empty during development. Delete that file to reset to a clean state.
- See [progress.md](../progress.md) for what's actually built, [production-readiness.md](../production-readiness.md) for what's left before shipping, and [context.md](../context.md) for orientation if you're a fresh agent/contributor picking this up.

