# Cartridge-OS
A PC Game launcher that detects games installed on the system with the ability of user to add there own directories to make the ease of launching games from couch

Turn your Windows gaming PC into a true console experience — controller-first, fullscreen, and deeply integrated with the OS, without giving up any of the flexibility Windows gives you.

Inspired by Steam Big Picture, SteamOS, Playnite, LaunchBox, and the Xbox/PlayStation dashboards — but built to go further with native OS-level integration.

See `features.md` for a full, current-state feature list (this section below is the pitch, not necessarily up to the minute).

---

## ✨ Core Features

### No Accounts, No Sign-In
Fully offline. No forced login, no cloud account, no sign-up wall. Plug in a controller and go.

### Detects Every Game You Own
Automatically scans and finds installed games — regardless of where they came from, including standalone executables and installs not registered with any launcher. If it's installed on your PC, Cartridge OS will find it.

### Multi-Launcher Support
Pulls your library from every major platform, including:
- Steam
- Epic Games Launcher
- Ubisoft Connect
- EA App
- GOG Galaxy
- Battle.net
- Riot Client
- Xbox PC App
- Emulators
- Standalone executables

### Runs Quietly in the Background
Launch it once and it stays running — starts automatically with Windows and lives in the background (tray + service), just like Steam Input, DS4Windows, or SCP Toolkit.

### Seamless In-Game Overlay
An Nvidia-overlay-style in-game overlay lets you exit back to the launcher without ever touching a keyboard or mouse — fully controller-navigable while open, and only ever appears while a game is actually running.

### Controller-First Navigation
The entire UI — from boot to launch to returning from a game — is designed to be fully navigable with a controller. No keyboard, no mouse required.

### Broad Controller Compatibility
Supports Xbox, PlayStation, and generic controllers via XInput, DirectInput, and HID, including devices like:
- Xbox controllers
- DualShock 3 / DualShock 4
- EasySMX D10
- Other DirectInput/HID gamepads

### Polished, Console-Grade UI
Fullscreen, hardware-accelerated, themeable interface with sound effects and a hidden mouse cursor for a true dashboard feel.

---

## 📖 User Guide

### Starting Cartridge OS

Run `CartridgeOS.Launcher.exe`. It's a single-instance app: the first launch starts a lightweight background core (tray icon + controller/hotkey listener) and opens the fullscreen launcher window; running the exe again while it's already open just brings that window back to the front instead of starting a second copy.

Closing the launcher window (the X button) doesn't quit Cartridge OS — it destroys the window to free its memory and keeps the tray icon running in the background. Reopen it from the tray icon (click or double-click), or by running the exe again.

The launcher window opens fullscreen, borderless, and always-on-top — that's intentional, it's built to feel like a console dashboard rather than a desktop app.

### Building your library

Three ways to add games, all in **Settings → Library** (the gear beside the battery, or Tab / View):

- **Scan for Games** — checks Steam, Epic, Riot, GOG, Ubisoft Connect, EA App, and Battle.net for anything installed, and adds it automatically. Safe to click any time; it skips launchers you don't have and games already in your library. It also re-runs on its own every 15 minutes, so newly-installed games show up without you doing anything.
- **Find More Games** — looks for games *not* tied to any launcher: standalone/DRM-free installs and Xbox app/PC Game Pass/Microsoft Store titles. By default it sweeps Program Files across every drive; the **Scan Directory** picker above the button lets you point it at a specific folder instead (an NVIDIA-style combo box of your last 5 picks, plus Browse...). Because this is a best-effort guess rather than a certainty, it shows you a checklist first — everything starts **unchecked**, so tick only what's actually a game, use **Select All**/**Unselect All** if that's faster, then **Add Selected**.
- **Add Game** — pick an executable (and optionally artwork) yourself, for anything the scanners miss entirely.

### Screens

Four pages, listed at the top centre (mouse click, gamepad L1/R1, or Q/E on the keyboard):

- **Home** — the default screen. The selected game's artwork fills the background, its name sits above its tile, and the time you've played it below. The other games follow in an endless row, with whatever doesn't fit stacked in a folder that opens the Library. What's playing on the PC shows above the right end of the row.
- **Recently Played** — a big card with a Continue button for the last game you played, the four before it, and a This PC panel (games installed, how long the launcher has been open, storage used).
- **Library** — the full, searchable wall of everything in your collection.
- **Settings** — everything you can change. Back (B / Esc) returns to the page you came from.

### Navigating

| Action | Controller | Keyboard | Mouse |
|---|---|---|---|
| Move around a screen | D-pad / left stick | Arrow keys | Click a tile |
| Switch Home / Recently Played / Library / Settings | L1 / R1 | Q / E | Click the page's name |
| Settings and back | View / Share | Tab | Click Settings |
| Launch the selected game | A | Enter / Space | Click the selected tile on Home, or double-click any tile |
| Add a game | Y | Insert | Settings → Add Game |
| Per-game menu (change wallpaper, revert, delete) | Menu/Start/Options | Apps key | Right-click a tile |
| Move the cursor | Right stick | — | — |
| Click | Right trigger | — | Left mouse button |
| Toggle overlay | Guide / PS button (while a game is running) | Ctrl+Shift+O | — |
| Open power menu | Start | F4 | Header power button (top-right) |

### The tray icon

Click or right-click it:
- **Open Cartridge OS** — brings back the launcher window (also works via left-click or double-click on the icon itself)
- **Exit Cartridge OS** — fully quits: removes the tray icon, stops the controller/hotkey listeners, and closes the launcher if it's open

### Known limitations (current build)

- The overlay won't render on top of true DirectX exclusive-fullscreen games (bypasses the desktop compositor entirely) — windowed/borderless games are fine.
- The scanners for GOG, Ubisoft Connect, EA App, Battle.net, and Xbox/Store are best-effort (no documented format to read, unlike Steam/Epic/Riot) — if one misses a game, use **+ Add Game**.
- Sound effects are placeholder tones, not final sound design.

See `production-readiness.md` for the full list of what's left before this is a finished product.

---

## 🧱 Tech Stack

| Layer | Technology |
|---|---|
| Language | Rust (2021 edition) |
| UI | egui on OpenGL, windows by winit |
| Windows APIs | The `windows` crate (XInput, WinRT, Win32) |
| Database | SQLite |
| IPC | Named Pipes |

---

## 🏗️ Architecture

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

## 🛠️ Running & Testing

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

The original C#/WPF version is still in `src/`, and the Rust build uses its `Assets` folder. `context.md`, `progress.md`, `features.md` and `production-readiness.md` describe the C# version.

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
- See `progress.md` for what's actually built, `production-readiness.md` for what's left before shipping, and `context.md` for orientation if you're a fresh agent/contributor picking this up.

---

## 🗺️ Roadmap

### Version 1
- Fullscreen launcher
- Controller navigation
- Manual game launching
- Game artwork support
- Recent games list
- Hidden tray icon

### Version 2
- Automatic library detection across all launchers
- Controller-to-mouse emulation (right stick as cursor)
- Custom themes
- Sound effects
- Background scanning

### Version 3
- In-game overlay support
- Suspend and resume functionality
- Discord Rich Presence
- Cloud synchronization
- Plugin support

---

## 📝 Release Notes

### 1.3.1

- Added: updates download by themselves, with a progress button beside Settings. Restart now to update, or later: it then happens the next time Cartridge OS starts.
- Added: a music panel for Spotify with your recent songs, playlists and search. **This needs Spotify Premium** and a free Client ID from Spotify; the panel shows the steps.
- Added (**in testing**): a Discord panel to join and leave voice channels, mute and deafen. Until Discord approves the app, it only works for people invited as testers.
- Added: album art in the player on Home, and icons for a plugged-in battery, Wi-Fi and Ethernet.
- Changed: Settings is now a button beside the battery. Home backgrounds are sharp still pictures that drift slowly.
- Fixed: missing artwork for games with shortened names, and blurry backgrounds.

### 1.3.0

- Changed: new look for the whole launcher. Artwork fills the screen, games are bigger, and Settings is a page of its own instead of a side panel.
- Changed: the name of the selected game is above its tile and the time played below; "now playing" moved above the right end of the row.
- Added: Q / E switch pages on the keyboard.
- Added: a message in the launcher when a game can't be started (it used to be a Windows notification, hidden behind the fullscreen window).
- Fixed: closing the on-screen search keyboard with Done threw the search away.
- Changed: rewritten in Rust. The setup file is much smaller, and your library, settings and artwork are kept.

### 1.2.0

- Fixed: "Quit Game" from the in-game overlay could silently do nothing for games launched via a stub/updater exe (e.g. Plants vs Zombies) — it now also closes the real game process, not just the already-exited stub.
- Fixed: the launcher window could get stuck behind another app after alt-tabbing away from it.
- Fixed: moving the launcher to another monitor with Win+Shift+Left/Right could leave it sized for the wrong monitor.
- Fixed: the Home screen's Play button icon rendered outlined instead of filled on some Windows font versions (Home and Recently Played).
- Fixed: holding Left/Right on the Home carousel switched tiles faster than the slide animation and nav sound could keep up with.
- Fixed: navigation sounds queued up and played back-to-back after releasing a held direction, instead of each new sound cutting off the previous one immediately.
- Added: a Minimize option in the Power menu.
- Added: a countdown ring around the Home screen's Play button showing time left before the carousel auto-advances.
- Added: "Search Artwork Online" / "Search Home Background Online" — opens a browser image search for the selected game, from the Library right-click menu.
- Changed: each game can now have its own Home screen background image (previously one custom wallpaper applied to every game). Set/cleared per-game from the Library right-click menu (Change Home Background / Revert Home Background).
- Changed: Settings' "Wallpaper" tab renamed to "Artwork".

---

## 📌 Project Status

Version 1 and most of Version 2 are built and running (see the User Guide above and `progress.md` for detail): fullscreen launcher, controller/keyboard/mouse navigation, artwork, recent games, manual add, all 7 launcher scanners plus the heuristic standalone/Xbox scanners, background rescanning, sound effects, named-pipe IPC to the Service, and right-stick mouse emulation. Not yet production-ready — see `production-readiness.md` for what's left before shipping (packaging, installer, reliability hardening, testing on real hardware/installs).

---

## 🔒 License

This is a commercial, closed-source project. The repository is private and the source code is not open for redistribution.
