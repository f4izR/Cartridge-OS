# Changelog

All user-facing changes to Cartridge OS are tracked here, release by release. This is the
source for the release notes shown to users when an update is available (see
`Services/UpdateChecker.cs`).

Format loosely follows [Keep a Changelog](https://keepachangelog.com/): entries are grouped as
**Added** / **Changed** / **Fixed**, newest release first. Write entries for what a user would
notice, not internal implementation detail — that level of detail belongs in `progress.md`, not
here.

## How to keep this updated

- Add entries under **[Unreleased]** as user-facing changes land — don't batch it all up at
  release time, it's easy to forget what shipped three weeks ago.
- When cutting a release (bumping `version` in `rust/Cargo.toml`, `installer/CartridgeOS.iss` and `version.json`), rename
  `[Unreleased]` to the new version + today's date, and start a fresh empty `[Unreleased]` above
  it.
- Skip pure dev/internal changes (refactors, self-checks, dependency bumps with no visible
  effect) — if a user wouldn't notice it, it doesn't belong here.

## [Unreleased]

## [1.4.0] - 2027-01-01

### Added
- A new logo: a pink game cartridge, used for the app icon, the header and everywhere else.
- A new startup animation: the cartridge drops into its console, clicks and lights up.
- Start with Windows can be turned on and off in Settings, under General.

### Changed
- Pink is the new default accent color. If you were on the old blue default, it changes once; pick Cyan in
  Settings to go back. Any other color you chose stays.
- A new screen saver: your games' own artwork behind the clock, with what you played last and the music that's on.

### Removed
- The screen saver's built-in photos and music, and the folder and volume settings for them. The
  download is 7 MB instead of 47 MB.

## [1.3.1] - 2026-12-31

### Added
- The battery icon shows when the PC is plugged in.
- The connection icon tells Wi-Fi and Ethernet apart.
- A music panel on Home (click the player, M on the keyboard, or X / □): shuffle, repeat, jumping within a song, and,
  once Spotify is connected, your recently played songs, your playlists and search. Connecting needs Spotify Premium.
- The player on Home shows the album art.
- Spotify is found by itself, and comes first when several apps can play.
- Updates download by themselves. A button beside Settings shows the progress, and once done you choose: restart now,
  or later, in which case it updates the next time Cartridge OS starts. No installer to click through.
- In testing: a Discord panel (the button beside Settings, V on the keyboard, or the menu button on Home): see who is in your
  servers' voice channels, join and leave them, mute and deafen. The call stays in your own Discord app.
  Until Discord approves the app, it only works for people invited as testers.

### Changed
- Settings moved from the pages in the middle to a button beside the battery.
- Home backgrounds are sharp still pictures that drift slowly, instead of animations.
- Sharper covers for Steam games, and covers from other sources when Steam has none.
- Games with a shortened name, like "ACBlackFlag", now get their artwork by the folder they are installed in.

### Fixed
- Blurry Home backgrounds: large pictures were shrunk too far, and when a download timed out a small
  cover was stretched over the whole screen.

## [1.3.0] - 2026-12-30

### Added
- Settings is a page of its own at the top, next to Home, Recently Played and Library.
- Q and E switch pages on the keyboard.
- A message in the launcher when a game can't be started. It used to be a Windows notification,
  hidden behind the fullscreen window.
- Launching a game now shows a fullscreen splash with that game's own artwork and a subtle zoom
  animation (PS5 / Steam Big Picture-style), covering the gap before the game's window appears,
  instead of dropping straight to the desktop. Cartridge OS still minimizes to tray as before
  once that's done.
- Power menu now shows an icon per action (Minimize, Exit to Desktop, Shut Down Cartridge OS),
  matching the Android/Pixel-style power menu look.

### Changed
- New look for the whole launcher: artwork fills the screen, games are bigger, and text is easier
  to read from the couch.
- Home: the selected game's name is above its tile and the time played below it. Now playing sits
  above the right end of the row. Games that don't fit are stacked in a folder that opens Library.
- Home: clicking the selected tile starts the game. The separate Play button is gone.
- Messages stack under the clock instead of covering the top of the screen.
- Cartridge OS has been rewritten in Rust. The setup file is much smaller and nothing else needs
  to be installed. Your library, settings and artwork are kept.
- Power menu items are now color-coded by severity (neutral for Minimize, informational for
  Exit to Desktop, brand color for Shut Down Cartridge OS) and the keyboard/controller focus
  highlight now tints in that same color, so it's clearer what you're about to select while
  navigating.

### Fixed
- Closing the on-screen search keyboard with Done threw the search away.

## [1.2.0] - 2026-08-22

### Added
- Home screen: per-game visibility control (hide/show individual games from Home).
- App theming support and windowed-mode plumbing.

### Changed
- Various Settings UI adjustments.

### Fixed
- Assorted bug fixes alongside the settings UI changes.

## [1.1.0]

### Added
- Controller button prompts shown on-screen based on connected controller type.
- Rename game feature.
- On-screen keyboard for text entry without a physical keyboard.
- Keyboard hint keys shown when no controller is connected.

### Fixed
- Settings/Search gamepad focus bugs.
- Resume-game handling improvements.

## [1.0.2]

### Fixed
- DualShock 4 analog stick mapping.
- Cursor lock UX issues.
- CS2 minimize glitch.
- Tile sizing now responsive to window size.

## [1.0.1]

### Fixed
- Controller D-Pad and cursor navigation across Settings, Power menu, in-game overlay, and game
  options screens.

## [1.0.0] - Beta

Initial public beta.

### Added
- Fullscreen launcher with controller, keyboard, and mouse navigation.
- Automatic game detection for Steam, Epic, GOG, Ubisoft Connect, EA App, Battle.net, Riot, and
  Xbox/Microsoft Store, plus manual "Add Game" and a heuristic scan for standalone executables.
- Recently Played row and PS5-style carousel Home screen.
- In-game overlay (toggle via controller Start or a hotkey) with Return to Cartridge OS / Quit
  Game.
- Discord Rich Presence integration.
- System tray integration with single-instance launching.
- Background game rescanning.
- Online artwork lookup (SteamGridDB / TheGamesDB) for games without local box art.
