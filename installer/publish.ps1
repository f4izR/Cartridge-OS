# Builds the Rust Launcher + Service and lays them out for the Inno Setup installer to package. The
# result needs nothing else installed: no .NET runtime and no Visual C++ redistributable.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $PSScriptRoot "publish"

# From inside rust\, so that rust\.cargo\config.toml applies.
Push-Location "$root\rust"
try {
    cargo build --release --locked -p cartridge-launcher -p cartridge-service
    if ($LASTEXITCODE -ne 0) { throw "Build failed" }
} finally {
    Pop-Location
}

Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$out\Launcher", "$out\Service" | Out-Null
$built = "$root\rust\target\release"
Copy-Item "$built\cartridge-launcher.exe" "$out\Launcher\CartridgeOS.Launcher.exe"
Copy-Item "$built\cartridge-service.exe" "$out\Service\CartridgeOS.Service.exe"
Copy-Item -Recurse "$root\src\CartridgeOS.Launcher\Assets" "$out\Launcher\Assets"

Write-Output "Published to $out"
