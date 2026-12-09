# Builds the shippable folder, its checksums, and its zip.
#
#   pwsh -File scripts/package.ps1
#   $env:UMML_SIGN_PFX = "C:\certs\umml.pfx"; $env:UMML_SIGN_PASSWORD = "..."
#   pwsh -File scripts/package.ps1 -Sign
#
# Binaries are built into a staging target directory and *moved* into place instead
# of copied: on this machine a copy of an unsigned build is refused by Windows with
# "access denied", while a file that was built or renamed in place runs.
#
# Signing is optional on purpose. Without a certificate the package is still built,
# and the README tells the user what Windows may do to it. With one, every binary is
# signed with a timestamp and verified before it ships.

param(
    [string]$Configuration = "release",
    [string]$OutRoot = (Join-Path $PSScriptRoot "..\dist"),
    [switch]$Sign
)

$ErrorActionPreference = "Stop"

# Fail before a three-minute build if there is nothing to sign with.
if ($Sign -and -not $env:UMML_SIGN_PFX -and -not $env:UMML_SIGN_THUMBPRINT) {
    throw "nothing to sign with: set UMML_SIGN_PFX (+UMML_SIGN_PASSWORD) or UMML_SIGN_THUMBPRINT"
}

$repo = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
# Normalise before using it in string replacements: `..\dist` would not match the
# absolute paths Get-ChildItem returns, and the checksums would name the machine.
$OutRoot = [System.IO.Path]::GetFullPath($OutRoot)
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

# --- signing ---------------------------------------------------------------
# Certificate routes (see docs/SIGNING.md): a PFX from Certum, or a certificate in
# the store identified by thumbprint. SignPath signs in its own pipeline and is
# configured in CI instead, so it does not need this branch.

function Find-SignTool {
    $command = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($command) { return $command.Source }
    $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
    if (-not (Test-Path $kits)) { return $null }
    return Get-ChildItem $kits -Directory |
        Sort-Object Name -Descending |
        ForEach-Object { Join-Path $_.FullName "x64\signtool.exe" } |
        Where-Object { Test-Path $_ } |
        Select-Object -First 1
}

$signed = $false
if ($Sign) {
    $signtool = Find-SignTool
    if (-not $signtool) {
        throw "signtool.exe not found. Install the Windows SDK or run without -Sign."
    }
    $pfx = $env:UMML_SIGN_PFX
    $password = $env:UMML_SIGN_PASSWORD
    $thumbprint = $env:UMML_SIGN_THUMBPRINT
    if (-not $pfx -and -not $thumbprint) {
        throw "nothing to sign with: set UMML_SIGN_PFX (+UMML_SIGN_PASSWORD) or UMML_SIGN_THUMBPRINT"
    }

    foreach ($name in $binaries) {
        $exe = Join-Path $stage $name
        if ($pfx) {
            & $signtool sign /fd SHA256 /f $pfx /p $password `
                /tr http://timestamp.digicert.com /td SHA256 $exe
        }
        else {
            & $signtool sign /fd SHA256 /sha1 $thumbprint /sm `
                /tr http://timestamp.digicert.com /td SHA256 $exe
        }
        if ($LASTEXITCODE -ne 0) { throw "signtool failed for $name" }
        & $signtool verify /pa $exe
        if ($LASTEXITCODE -ne 0) { throw "signature verification failed for $name" }
        Write-Host "signed and verified $name"
    }
    $signed = $true
}
else {
    Write-Host "not signing: pass -Sign with a certificate to produce a trusted package"
}

# --- contents -------------------------------------------------------------->

Copy-Item -Path (Join-Path $repo "ui") -Destination (Join-Path $stage "ui") -Recurse
Copy-Item -Path (Join-Path $repo "keys.json") -Destination (Join-Path $stage "keys.json")
Copy-Item -Path (Join-Path $repo "docs\SURFACES.md") -Destination (Join-Path $stage "SURFACES.md")
# A launcher that explains a blocked executable instead of showing nothing.
Copy-Item -Path (Join-Path $repo "scripts\windows\Run.cmd") -Destination (Join-Path $stage "Run.cmd")

$signingNote = if ($signed) {
    "Every executable in this package is code-signed and timestamped."
}
else {
    "This build is NOT code-signed, and the file name says so: Windows may warn before running it. See the steps below."
}

# The name says what it is: an unsigned build should not have to be opened to find
# out. When signing is wired, the suffix disappears on its own. Computed before the
# README so the text can name the file the user will actually see.
$label = if ($signed) { "" } else { "-unsigned" }
$zipName = "umml-$version-windows-x64$label.zip"
$zip = Join-Path $OutRoot $zipName

$readme = @"
Uma Mod Manager $version - Windows x64
=====================================

A player-side mod manager for Umamusume Pretty Derby (Global).

Run
---
  Run.cmd            double-click this: it starts the window, and if Windows blocks
                     the executable it explains what happened and what to try
  umml_ui.exe        the window, directly
  umml.exe help      the command line (--json everywhere)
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

Code signing
------------
$signingNote

If Windows shows "Windows protected your PC":
    More info  ->  Run anyway

If the window does not open at all and the error is only "access denied", an
antivirus or policy refused the executable. Add an exclusion for this folder, or
build from source (rust/README.md in the repository).

Verify before running
---------------------
SHA256SUMS.txt lists every file in this package, and the hash of the package
itself is published next to the download. To check:

    Get-FileHash .\$zipName -Algorithm SHA256
    # compare with the line in SHA256SUMS.txt
    certutil -hashfile .\umml_ui.exe SHA256
    # compare with the ui file's line in SHA256SUMS.txt

Undo
----
Every apply captures the vanilla file first. "Restore vanilla" in the window — or
"umml restore --dat <path>" — puts every file this manager owns back. The window
refuses to write while the game is running, and so does the CLI.

Scope
-----
Global server, Windows. Linux builds and runs but is not polished. Japan/Taiwan/
Korea are not supported by this build.
"@
Set-Content -Path (Join-Path $stage "README.txt") -Value $readme -Encoding utf8

# Checksums of the contents, then of the package itself next to it.
$hashLines = Get-ChildItem $stage -Recurse -File |
    Where-Object { $_.Name -ne "SHA256SUMS.txt" } |
    Sort-Object FullName |
    ForEach-Object {
        $relative = $_.FullName.Replace($stage, "").TrimStart('\')
        $hash = (Get-FileHash -Path $_.FullName -Algorithm SHA256).Hash.ToLower()
        "$hash  $relative"
    }
$hashLines | Set-Content -Path (Join-Path $stage "SHA256SUMS.txt") -Encoding ascii

# Remove packages from earlier runs: a stale zip next to the new one is a trap.
Get-ChildItem $OutRoot -Filter "umml-*-windows-x64*.zip" -ErrorAction SilentlyContinue |
    Remove-Item -Force -ErrorAction SilentlyContinue
Compress-Archive -Path $stage -DestinationPath $zip

$zipHash = (Get-FileHash -Path $zip -Algorithm SHA256).Hash.ToLower()
"$zipHash  $zipName" | Set-Content -Path (Join-Path $OutRoot "SHA256SUMS.txt") -Encoding ascii

Write-Host ""
Write-Host "folder: $stage"
Write-Host "zip:    $zip"
Write-Host "sha256: $zipHash"
if (-not $signed) {
    Write-Host "unsigned: the README explains what Windows may do about it" -ForegroundColor Yellow
}




