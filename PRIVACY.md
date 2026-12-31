# Cartridge OS Privacy Policy

Last updated: 31 December 2026

Cartridge OS is a game launcher for Windows, made by the developer of [f4izR/Cartridge-OS](https://github.com/f4izR/Cartridge-OS) ("we"). This page explains what it stores, what it sends, and to whom.

**In short:** your data stays on your PC. We run no servers, have no accounts, ads or analytics, and never receive your data. The app does contact other services, such as Discord, Spotify and game artwork sites, to do its job.

Some features described here arrive in versions after 1.3.0.

## What is stored on your PC

Everything is in `%LOCALAPPDATA%\CartridgeOS`:

- **Your library:** game names, where they are installed, launch options, artwork, when you last played and for how long.
- **Your settings**, including any artwork API keys you enter.
- **Discord and Spotify sign-ins**, only if you connect them. These are encrypted with Windows, for your Windows account. For Spotify, this includes your Client ID. We never see your passwords.
- **Log files** for finding problems. They can contain game names, file locations and error messages. They are never sent anywhere automatically.

To find your games, the app looks at other game launchers' files, installed programs, and folders on your PC. That list stays on your PC, apart from the names used to look up artwork, described below.

## What is sent to other services

Any service the app contacts can see your IP address, as with any website.

| Service | Why | What is sent |
|---|---|---|
| Steam's image server | Artwork for Steam games | The game's Steam ID |
| [SteamGridDB](https://www.steamgriddb.com) and [TheGamesDB](https://thegamesdb.net) | Artwork for games | The game's name or Steam ID, an API key, and, when the name isn't enough, the names of up to three folders the game is installed in |
| Microsoft's connection test page | Showing whether you are online | A plain request every few seconds while the app is running |
| GitHub | Checking for and downloading updates | A plain request |
| Google Images | Only when you choose to search for artwork online | The game's name, opened in your browser |
| Discord | See below | See below |
| Spotify | Only if you connect it, see below | See below |

## Discord

**Status:** while Discord is running on your PC, the app tells it which game you are playing, or that you are browsing your library, and since when. Discord may show this on your profile. You can turn this off in Discord's activity privacy settings.

**Voice panel:** this is optional, and works only after you approve it in Discord's own window. With your approval, the app can:

- read your basic Discord profile and the list of your servers;
- see the voice channels in a server you open, and who is in them: names, profile pictures, and whether they are muted, deafened or, in your own call, talking;
- join or leave a voice channel, and mute or deafen you, when you choose to.

This is used only to show and run the panel. Server, channel and member details are kept in memory while the app runs and are not saved to disk. The app does not read messages, and does not listen to or record calls. The sound stays in your Discord app. We do not sell Discord data, share it with anyone, or use it for ads or to train AI.

**To stop it:** choose **Disconnect** in the panel, which deletes the saved sign-in from your PC. To withdraw the approval itself, remove Cartridge OS under **User Settings → Authorized Apps** in Discord.

## Spotify and other music apps

The app reads what is playing on your PC from Windows, to show the song and its controls. This is not sent anywhere.

If you connect Spotify, the app asks Spotify for your recently played songs, your playlists and your search results, and tells it what to play. These are shown to you and not saved to disk. **Disconnect** deletes the saved sign-in from your PC. You can also remove access on your [Spotify apps page](https://www.spotify.com/account/apps/).

## Deleting your data

Uninstalling the app keeps your library, settings and sign-ins, so they are there if you install it again. To delete everything, close Cartridge OS and delete the folder `%LOCALAPPDATA%\CartridgeOS`. If you connected Discord or Spotify, also remove the app there as described above.

We hold no copy of your data, so there is nothing for us to delete or send you.

## Other services' policies

Those services handle what they receive under their own policies, including [Discord's](https://discord.com/privacy) and [Spotify's](https://www.spotify.com/legal/privacy-policy/).

## Changes and questions

If this policy changes, the new version will be posted on this page with a new date.

Questions? [Open an issue on GitHub](https://github.com/f4izR/Cartridge-OS/issues). Issues are public, so please don't include private information.
