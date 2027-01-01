# Cartridge OS Privacy Policy

Last updated: 1 January 2027

Cartridge OS is a game launcher for Windows, made by the developer of [f4izR/Cartridge-OS](https://github.com/f4izR/Cartridge-OS) ("we"). This page explains what it stores, what it sends, and to whom.

**In short:** your data stays on your PC. We run no servers, have no accounts, ads or analytics, and never receive your data. The app does contact other services, such as Discord, Spotify, YouTube, Steam and game artwork sites, to do its job.

## What is stored on your PC

Everything about you is in `%LOCALAPPDATA%\CartridgeOS`. The [README](README.md#where-everything-is) lists what each file and folder there is.

- **Your library:** game names, where they are installed, launch options, artwork, when you last played and for how long.
- **Your settings**, including any artwork API keys and YouTube Music playlists you add.
- **Information about your games** from Steam and Wikipedia, kept for a week so it isn't asked for every time.
- **Discord and Spotify sign-ins**, only if you connect them. These are encrypted with Windows, for your Windows account. For Spotify, this includes your Client ID. We never see your passwords.
- **Log files** for finding problems. They can contain game names, file locations and error messages. They are never sent anywhere automatically.

To show your achievements, the app reads the files the Steam app keeps on your PC for the Steam account signed in there. They are only shown to you: not copied, changed or sent anywhere.

To find your games, the app looks at other game launchers' files, installed programs, and folders on your PC. That list stays on your PC, apart from the names used to look up artwork and information, described below.

## The background service

The installer adds a small Windows service, shown in Task Manager as **Cartridge OS Service**. Its one job is to download and install new versions of Cartridge OS, which needs administrator rights that the app itself doesn't have. It waits until the app asks, and then contacts only GitHub.

It never opens your library, settings or sign-ins, doesn't watch what you do, and sends nothing about you. Downloaded updates and its own log, which holds only version numbers and errors, are in the folder Cartridge OS is installed in.

## What is sent to other services

Any service the app contacts can see your IP address, as with any website.

| Service | Why | What is sent |
|---|---|---|
| Steam's store, news and image servers | Artwork for your games, also those from other stores. When you open a game's page: its description, updates, screenshots and trailers | The game's Steam ID, or its name and, when that isn't enough, the name of the folder it is in |
| Wikipedia | A description, when you open the page of a game Steam doesn't have | The game's name, or the name of the folder it is in |
| [SteamGridDB](https://www.steamgriddb.com) and [TheGamesDB](https://thegamesdb.net) | Artwork Steam doesn't have | The game's name or Steam ID, an API key, and, when the name isn't enough, the name of the folder the game is in |
| GitHub | Checking for updates when the app starts and every four hours, and downloading them | A plain request |
| Google Images | Only when you choose to search for artwork online | The game's name, opened in your browser |
| Discord | See below | See below |
| Spotify | Only if you connect it, see below | See below |
| YouTube | Only if you add a playlist or open one, see below | See below |

Requests for artwork, game information and updates contain no account, Windows user name, playtime or achievements. They only say that they come from Cartridge OS. Covers are asked for one game at a time, but as with any website, a service could tell from your IP address that the requests belong together, and so which games you have. The app never adds your user name or the folders further up, but a name you gave a game yourself is sent as you wrote it.

### What opening a game's page does

1. **Is it a Steam game?** The app knows from your library on this PC. It doesn't ask Steam who you are, and doesn't sign in to or look at your Steam account online.
2. **Its store page.** The app asks Steam for the public page of that game, by its Steam ID. For a game from elsewhere, it first searches Steam's store for the name.
3. **Its announcements,** from Steam's public news, by the same ID.
4. **Pictures and trailers** on that page, from Steam's servers. Trailers only when you play them.
5. **Your achievements,** from the files Steam keeps on your PC. Only their small icons come from Steam's servers.
6. **Wikipedia,** only if Steam doesn't have the game.

The answers in steps 2 and 6 are kept on your PC for a week. To turn all of this off, switch off **Game Pages** in **Settings → Home**. Covers and backgrounds are still downloaded then.

## Discord

**Status:** while Discord is running on your PC, the app tells it which game you are playing, or that you are browsing your library, and since when. Discord may show this on your profile. You can turn this off in Discord's activity privacy settings.

**Voice panel:** this is optional, and works only after you approve it in Discord's own window. With your approval, the app can:

- read your basic Discord profile and the list of your servers;
- see the voice channels in a server you open, and who is in them: names, profile pictures, and whether they are muted, deafened or, in your own call, talking;
- join or leave a voice channel, and mute or deafen you, when you choose to.

Once you have approved it, the app connects to Discord on your PC whenever both are running, so that the home screen can show the call you are in.

This is used only to show and run the panel and that call. Server, channel and member details are kept in memory while the app runs and are not saved to disk. The app does not read messages, and does not listen to or record calls. The sound stays in your Discord app. We do not sell Discord data, share it with anyone, or use it for ads or to train AI.

**To stop it:** choose **Disconnect** in the panel, which deletes the saved sign-in from your PC. To withdraw the approval itself, remove Cartridge OS under **User Settings → Authorized Apps** in Discord.

## Spotify and other music apps

The app reads what is playing on your PC from Windows, to show the song and its controls. This is not sent anywhere.

If you connect Spotify, the app asks Spotify for your recently played songs, your playlists and your search results, and tells it what to play. These are shown to you and not saved to disk. **Disconnect** deletes the saved sign-in from your PC. You can also remove access on your [Spotify apps page](https://www.spotify.com/account/apps/).

**YouTube Music:** there is nothing to sign in to. When you add a playlist by its link, the app asks YouTube for that playlist's name and picture, and saves them on your PC with the link. When you open a playlist in the music panel, the app asks YouTube for its songs. When you play one, its page opens in your own browser, which then plays it with whatever account it is signed in to. To tell YouTube Music from other websites, the app looks at the titles of your open browser windows while a browser is playing something. The titles stay on your PC and are not saved.

## Deleting your data

**In the app,** under **Settings → Storage**:

- **Clear Cache** deletes downloaded pictures, information about games, and logs.
- **Reset Cartridge OS** does that too, puts every setting back to its default, and deletes your Discord and Spotify sign-ins, playlists and API keys from your PC. Your games, their playtime and the pictures you picked for them stay.

**Everything:** uninstalling the app keeps your library, settings and sign-ins, so they are there if you install it again. To delete them, close Cartridge OS and delete the folder `%LOCALAPPDATA%\CartridgeOS`. If you connected Discord or Spotify, also remove the app there as described above.

We hold no copy of your data, so there is nothing for us to delete or send you.

## Other services' policies

Those services handle what they receive under their own policies, including [Discord's](https://discord.com/privacy), [Spotify's](https://www.spotify.com/legal/privacy-policy/), [Steam's](https://store.steampowered.com/privacy_agreement/), [YouTube's](https://policies.google.com/privacy) and [Wikipedia's](https://foundation.wikimedia.org/wiki/Policy:Privacy_policy).

## Changes and questions

If this policy changes, the new version will be posted on this page with a new date.

Questions? [Open an issue on GitHub](https://github.com/f4izR/Cartridge-OS/issues). Issues are public, so please don't include private information.
