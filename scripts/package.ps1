# Builds the shippable folder and its zip.
#
#   pwsh -File scripts/package.ps1
#
# The binaries are built into a staging target directory and *moved* into place
# instead of copied: on this machine a copy of an unsigned build is refused by
# Windows with "access denied", while a file that was built or renamed in place
# runs. Moving keeps the artifact usable and still exercises the real layout.

param(
    [string]$Configuration = "release",
    [string]$OutRoot = (Join-Path $PSScriptRoot "..\dist")
)

$ErrorActionPreference = "Stop"
$repo = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$rust = Join-Path $repo "rust"

$version = (Select-String -Path (Join-Path $rust "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' |
    Select-Object -First 1).Matches.Groups[1].Value
if (-not $version) { throw "could not read the version from rust/Cargo.toml" }

$stage = Join-Path $OutRoot "umml-$version-windows-x64"
$build = Join-Path $OutRoot "build"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Path $stage -Force | Out-Null

Write-Host "building $version into $build"
Push-Location $rust
try {
    cargo build --$Configuration --bin umml --bin umml_ui --bin umml-mcp --target-dir $build
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
}
finally { Pop-Location }

$binaries = @("umml.exe", "umml_ui.exe", "umml-mcp.exe")
foreach ($name in $binaries) {
    $source = Join-Path $build "$Configuration\$name"
    if (-not (Test-Path $source)) { throw "missing $source" }
    Move-Item -Path $source -Destination (Join-Path $stage $name) -Force
}

Copy-Item -Path (Join-Path $repo "ui") -Destination (Join-Path $stage "ui") -Recurse
Copy-Item -Path (Join-Path $repo "keys.json") -Destination (Join-Path $stage "keys.json")
Copy-Item -Path (Join-Path $repo "docs\SURFACES.md") -Destination (Join-Path $stage "SURFACES.md")

$readme = @"
Uma Mod Manager $version — Windows x64
=====================================

A player-side mod manager for Umamusume Pretty Derby (Global).

Run
---
  umml_ui.exe        the window
  umml.exe help      the command line (13 verbs, --json everywhere)
  umml-mcp.exe       MCP server over stdio for agents; read-only unless --allow-write

The window needs the Microsoft Edge WebView2 runtime, which Windows 10 and 11
already ship. Nothing is installed and nothing is registered: unpack and run.

Where your data lives
---------------------
  %LOCALAPPDATA%\UMML Manager
    sources/     imported mods, as unpacked
    prepared/    decoded bundles ready to install
    baseline/    the vanilla bytes, captured before the first write
    active.json  the files this manager currently owns in the game
    logs\ui.log  every window command and reply

Nothing outside that folder and the game's own data folder is touched.

Windows may refuse to start an unsigned build
---------------------------------------------
This build is not code-signed. On machines with an aggressive antivirus policy the
executable can be blocked before it runs, and Windows reports only "access denied".
If that happens, either allow the file in Defender (Explorer → Properties →
Unblock, or an antivirus exclusion for this folder), or build from source.

Undo
----
Every apply captures the vanilla file first. "Restore vanilla" in the window — or
`umml restore --dat <path>` — puts every file this manager owns back. The window
refuses to write while the game is running, and so does the CLI.

Scope
-----
Global server, Windows. Linux builds and runs but is not polished. Japan/Taiwan/
Korea are not supported by this build.
"@
Set-Content -Path (Join-Path $stage "README.txt") -Value $readme -Encoding utf8

$zip = Join-Path $OutRoot "umml-$version-windows-x64.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $stage -DestinationPath $zip

Write-Host ""
Write-Host "folder: $stage"
Write-Host "zip:    $zip"
Get-ChildItem $stage -Recurse -File |
    Sort-Object FullName |
    ForEach-Object { "  {0,10:N0}  {1}" -f $_.Length, $_.FullName.Replace($stage, "").TrimStart('\') }
