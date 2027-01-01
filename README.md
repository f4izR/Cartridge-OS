<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="src/CartridgeOS.Launcher/Assets/logo-with-name.png">
    <img src="docs/images/logo-for-light.png" width="420" alt="Cartridge OS logo">
  </picture>
</p>

<h1 align="center">Cartridge OS: a controller-first game launcher for Windows</h1>

<p align="center">
  All your PC games on one fullscreen, console-style home screen.<br>
  Steam, Epic Games, GOG, EA App, Ubisoft Connect, Battle.net, Riot, Xbox and standalone games.
</p>

<p align="center">
  <a href="https://github.com/f4izR/Cartridge-OS/releases/latest"><b>Download for Windows</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#controls">Controls</a> ·
  <a href="#faq">FAQ</a> ·
  <a href="CHANGELOG.md">What's new</a>
</p>

<p align="center">
  <a href="https://github.com/f4izR/Cartridge-OS/releases/latest"><img src="https://img.shields.io/github/v/release/f4izR/Cartridge-OS?label=version" alt="Latest version"></a>
  <a href="https://github.com/f4izR/Cartridge-OS/releases"><img src="https://img.shields.io/github/downloads/f4izR/Cartridge-OS/total" alt="Number of downloads"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6" alt="For Windows 10 and 11">
</p>

![The Cartridge OS home screen: a row of games over fullscreen artwork](docs/images/cartridge-os-home.jpg)

![A game's page: description, trailer, latest updates and screenshots](docs/images/cartridge-os-game-page.jpg)

**Cartridge OS is a free game launcher that turns a Windows PC into a console for the couch.** It finds the games you already have, whichever store they came from, and lets you browse and start them with an Xbox or PlayStation controller. No account needed.

## Features

- **One library for every store.** Finds games from Steam, Epic Games, GOG Galaxy, Ubisoft Connect, EA App, Battle.net and Riot, and checks for new ones every 15 minutes. It can also look for Xbox app and standalone games, or you add any program yourself.
- **Made for a controller.** Xbox, PlayStation (DualShock and DualSense) and most other controllers. The right stick moves the mouse, so you can stay on the couch.
- **Covers and backgrounds by themselves.** Artwork is found online, and you can replace it for each game.
- **In-game overlay.** Press the Guide or PS button to go back to the launcher or quit the game.
- **Music on the home screen.** See what's playing, pause and skip. With Spotify Premium you can also browse your playlists and search, and YouTube Music playlists play from their links.
- **A page for every game.** Press Down for its description, your Steam achievements, the latest updates, screenshots and trailers, without leaving the app. Also for games from other stores.
- **Your playtime.** Time played, last played, and a Continue button for your latest game.
- **Updates itself.** New versions download in the background and install when you choose.
- **Your colours, sounds and screen saver.** When you're away, your games' artwork drifts behind a clock, with your latest games and the music that's on.
- **Private.** Your library stays on your PC. See the [Privacy Policy](PRIVACY.md).

| Library | Recently Played |
|---|---|
| ![Library screen with a wall of game covers and a search button](docs/images/cartridge-os-library.jpg) | ![Recently Played screen with a Continue button, playtime and storage](docs/images/cartridge-os-recently-played.jpg) |

![Settings screen: scan for games from Steam, Epic, GOG, Ubisoft, EA, Battle.net and Riot](docs/images/cartridge-os-settings.jpg)

> **In testing:** a Discord panel to join voice channels, mute and deafen, with your current call on the home screen. Until Discord approves the app, it only works for people invited as testers.

## Install

1. Download **CartridgeOS-Setup.exe** from the [latest release](https://github.com/f4izR/Cartridge-OS/releases/latest).
2. Run it. If Windows shows "Windows protected your PC", choose **More info**, then **Run anyway**. The setup file isn't signed yet.
3. Open Cartridge OS, go to **Settings** (the gear beside the battery) and choose **Scan for Games**.

It needs 64-bit Windows 10 or 11.

## Add your games

All in **Settings → Library**:

- **Scan for Games** adds everything installed through Steam, Epic, GOG, Ubisoft Connect, EA App, Battle.net and Riot.
- **Find More Games** looks for standalone and DRM-free games, and games from the Xbox app or Microsoft Store. It shows a list first, and you tick what should be added.
- **Add a Game** lets you pick any program yourself.

## Controls

| Action | Controller | Keyboard |
|---|---|---|
| Move around | D-pad or left stick | Arrow keys |
| Play the selected game | A / ✕ | Enter |
| Back | B / ○ | Esc |
| Change a setting | Left, right | Left, right |
| Change page | LB, RB / L1, R1 | Q, E |
| About the selected game, on Home | Down | Down |
| First or last game, on Home | LT, RT / L2, R2 | Home, End |
| Previous or next song, on Home | Right stick | P, N |
| Settings | View / Share | Tab |
| Music on Home, search in Library | X / □ | M on Home |
| Add a game | Y / △ | Insert |
| Game options in Library, Discord on Home | Menu / Options | Menu key, V for Discord |
| Overlay in a game, or back to it | Guide / PS | Ctrl+Shift+O |
| Open from the desktop | Guide / PS | |
| Power menu | Guide / PS | F4 |
| Move the mouse and click, except on Home | Right stick, right trigger | |

Closing the window keeps Cartridge OS in the tray beside the clock. Right-click the icon there to exit completely.

## Where everything is

| What | Folder |
|---|---|
| The app (about 20 MB) | `C:\Program Files\Cartridge OS`, unless you chose another folder when installing |
| Your library, settings and pictures | `%LOCALAPPDATA%\CartridgeOS`, which is `C:\Users\<you>\AppData\Local\CartridgeOS` |

To open the second one, use **Settings → Storage → Open Data Folder**, or paste the path into the address bar of File Explorer. In it:

| File or folder | What it is | Can I delete it? |
|---|---|---|
| `ArtworkCache\downloaded`, and the pictures directly in `ArtworkCache` | Covers and backgrounds | Yes, they are downloaded again |
| `ArtworkCache\custom` | Pictures you picked for games | Only if you don't want them any more |
| `GameInfo` | Descriptions for the game pages | Yes |
| Files ending in `.log` | Notes for finding problems | Yes |
| `settings.json` | Your settings | Yes, that resets them |
| `discord.dat`, `spotify.dat` | Your sign-ins, encrypted | Yes, that signs you out |
| `games.db` | **Your library and playtime** | Only to start from nothing |

**Running out of space?** **Settings → Storage → Clear Cache** deletes everything here that can be downloaded again, and shows how much that is. **Reset Cartridge OS** on the same page also puts every setting back to its default. Your games and playtime stay. To delete files by hand, exit Cartridge OS first: right-click its icon beside the clock.

Uninstalling removes the app, but keeps your data folder in case you come back.

## The background service

Task Manager shows a **Cartridge OS Service**. It downloads and installs new versions. Programs in `C:\Program Files` can only be replaced with administrator rights, so without it, Windows would ask for your permission at every update.

It starts with Windows and then waits, using next to no memory and no processor time, until the app asks it for an update. It doesn't open your library or settings, and contacts only GitHub. You can turn it off in Windows' **Services** app. You then install updates yourself.

## FAQ

### Is Cartridge OS free?
Yes. There are no ads, and you don't need an account.

### Does it replace Steam or the Epic Games Launcher?
No. It starts your games through them, so they stay installed.

### How is it different from Steam Big Picture?
Big Picture is part of Steam. Cartridge OS puts games from all the supported stores in the same row and finds most of them by itself.

### Which controllers work?
Xbox controllers, PlayStation DualShock and DualSense, and most others that Windows recognises. Mouse and keyboard work everywhere too.

### Does it include games?
No. It only shows and starts the games already on your PC.

### A game is missing. What can I do?
Try **Find More Games**, or choose **Add a Game** and pick its program. GOG, Ubisoft Connect, EA App, Battle.net and Xbox games are harder to detect than Steam, Epic and Riot ones.

### What does it send to the internet?
The name or Steam ID of a game, to find its cover, description and updates. Never your Steam account, playtime or achievements. We have no servers and collect nothing. If Discord is running, it is told what you play, as with other games; you can turn that off in Discord. The [Privacy Policy](PRIVACY.md) lists every request.

### Why doesn't the overlay show in my game?
Games in exclusive fullscreen draw over everything else. Switch the game to borderless or windowed mode.

## Help and ideas

Found a problem or have an idea? [Open an issue](https://github.com/f4izR/Cartridge-OS/issues). If you like Cartridge OS, a star helps other people find it.

## For developers

Cartridge OS is written in Rust, with egui on OpenGL. [How to build and test it](docs/DEVELOPMENT.md).

## License

Free to download and use under the [Terms of Service](TERMS.md). The source code can be read here, but it has no open-source license: all rights are reserved.

Cartridge OS is an independent project, not made or endorsed by the companies mentioned here. Names, logos and game artwork belong to their owners. The pictures show free, open-source games with example playtimes.
