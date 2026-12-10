# Builds the Windows installer from the packaged folder.
#
#   pwsh -File scripts/build-installer.ps1
#
# Requires Inno Setup 6 (https://jrsoftware.org/isinfo.php). CI installs it with
# Chocolatey; locally it is usually in Program Files. The portable zip stays as an
# alternative for people who do not want an installer.

param(
    [string]$OutRoot = (Join-Path $PSScriptRoot "..\dist")
)

$ErrorActionPreference = "Stop"
$repo = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$rust = Join-Path $repo "rust"

$version = (Select-String -Path (Join-Path $rust "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' |
    Select-Object -First 1).Matches.Groups[1].Value
if (-not $version) { throw "could not read the version from rust/Cargo.toml" }

$stage = Join-Path $OutRoot "umml-$version-windows-x64"
if (-not (Test-Path $stage)) {
    throw "the package folder is missing: run scripts/package.ps1 first"
}

$iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
    foreach ($candidate in @(
            (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
            (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")
        )) {
        if (Test-Path $candidate) { $iscc = $candidate; break }
    }
}
if (-not $iscc) {
    throw "ISCC.exe not found. Install Inno Setup 6, or keep using the portable zip."
}

Write-Host "building installer $version with $iscc"
Push-Location $repo
try {
    & $iscc "/DMyAppVersion=$version" "packaging\windows\installer.iss"
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }
}
finally { Pop-Location }

$setup = Join-Path $OutRoot "umml-$version-windows-x64-setup.exe"
if (-not (Test-Path $setup)) { throw "the installer was not produced: $setup" }

# The checksum file is published next to the assets; add the installer to it.
$setupHash = (Get-FileHash -Path $setup -Algorithm SHA256).Hash.ToLower()
$sums = Join-Path $OutRoot "SHA256SUMS.txt"
$existing = if (Test-Path $sums) { Get-Content $sums } else { @() }
$existing = $existing | Where-Object { $_ -notmatch [regex]::Escape((Split-Path $setup -Leaf)) }
@($existing) + "$setupHash  $(Split-Path $setup -Leaf)" | Set-Content -Path $sums -Encoding ascii

Write-Host "installer: $setup"
Write-Host "sha256:    $setupHash"
