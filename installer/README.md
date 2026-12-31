# Building the installer

Requires Inno Setup 6 (`winget install JRSoftware.InnoSetup --scope user`).

```
powershell -ExecutionPolicy Bypass -File installer\publish.ps1
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\CartridgeOS.iss
```

Output: `installer\output\CartridgeOS-Setup.exe`. Requires admin to run (installs to
`Program Files`, registers the `CartridgeOS` Windows Service).

## Releasing an update

Installed copies update themselves, but only to a release whose hash they can check:

1. Bump the version in `rust/Cargo.toml`, `CartridgeOS.iss` and `version.json`, then build as above.
2. Publish the GitHub release with `CartridgeOS-Setup.exe` attached.
3. Put the setup file's hash (`(Get-FileHash installer\output\CartridgeOS-Setup.exe).Hash`) in `version.json`
   as `sha256` and push that to `main`. Without a hash the launcher only offers the installer as a download.

To try updating without publishing, build with `CARTRIDGEOS_TEST_UPDATES` set to a local address such as
`http://127.0.0.1:9010/` that serves `version.json` and the setup file. Never release such a build.
