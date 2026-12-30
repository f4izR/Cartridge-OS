# Building the installer

Requires Inno Setup 6 (`winget install JRSoftware.InnoSetup --scope user`).

```
powershell -ExecutionPolicy Bypass -File installer\publish.ps1
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\CartridgeOS.iss
```

Output: `installer\output\CartridgeOS-Setup.exe`. Requires admin to run (installs to
`Program Files`, registers the `CartridgeOS` Windows Service).
