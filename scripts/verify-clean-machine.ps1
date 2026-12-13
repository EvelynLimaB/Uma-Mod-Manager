# Verifies a build on a clean Windows, using Windows Sandbox.
#
#   pwsh -File scripts/verify-clean-machine.ps1
#   pwsh -File scripts/verify-clean-machine.ps1 -Setup dist\umml-0.2.1-windows-x64-setup.exe
#
# The sandbox has a fresh user, a fresh registry and default Defender settings — which
# is the closest thing to "another machine" this repository can reach without a VM.
# It catches things unit tests cannot: a missing C runtime, a WebView2 dependency,
# an installer that needs elevation.
#
# The result comes back as a text file through the mapped folder; the sandbox is closed
# at the end unless -Keep is passed. Logon automation inside Windows Sandbox is slow and
# occasionally does not run; if nothing appears, run it again before suspecting the app.

param(
    [string]$Package = (Join-Path $PSScriptRoot "..\dist"),
    [string]$Setup,
    [int]$WaitSeconds = 420,
    [switch]$Keep
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path "C:\Windows\System32\WindowsSandbox.exe")) {
    throw "Windows Sandbox is not available on this machine."
}

# A package folder is required: either the newest under dist, or an explicit one.
$folder = $null
if ($Setup) {
    if (-not (Test-Path $Setup)) { throw "setup not found: $Setup" }
}
else {
    if (-not (Test-Path $Package)) { throw "package root not found: $Package" }
    $folder = Get-ChildItem $Package -Directory -Filter "umml-*-windows-x64" |
        Sort-Object LastWriteTime -Descending |
        Select-Object -First 1
    if (-not $folder) { throw "no package folder under $Package; run scripts/package.ps1 first" }
    $folder = $folder.FullName
}

$stamp = Get-Date -Format "yyyyMMddHHmmss"
$share = Join-Path $env:TEMP "opencode\sandbox-$stamp"
New-Item -ItemType Directory -Path $share -Force | Out-Null
$result = "C:\share\result.txt"
$localResult = Join-Path $share "result.txt"

if ($Setup) {
    Copy-Item $Setup (Join-Path $share "setup.exe")
}
else {
    Copy-Item $folder (Join-Path $share "app") -Recurse
}

$run = @'
@echo off
echo started %DATE% %TIME% > C:\share\result.txt
'@
if ($Setup) {
    $run += @'

C:\share\setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /DIR=C:\app
echo installer-exit %ERRORLEVEL% >> C:\share\result.txt
'@
}
else {
    $run += @'

xcopy /e /i /q C:\share\app C:\app > nul 2>&1
echo copy-exit %ERRORLEVEL% >> C:\share\result.txt
'@
}
$run += @'

dir /b C:\app >> C:\share\result.txt 2>&1
C:\app\umml.exe --version >> C:\share\result.txt 2>&1
echo cli-exit %ERRORLEVEL% >> C:\share\result.txt
C:\app\umml_ui.exe --version >> C:\share\result.txt 2>&1
echo ui-exit %ERRORLEVEL% >> C:\share\result.txt
start "" C:\app\umml_ui.exe --manager C:\mgr
timeout /t 8 /nobreak > nul
tasklist /fi "imagename eq umml_ui.exe" >> C:\share\result.txt 2>&1
echo done >> C:\share\result.txt
'@
Set-Content -Path (Join-Path $share "run.cmd") -Value $run -Encoding ascii

# A UTF-8 BOM makes Windows Sandbox ignore the .wsb; the file must stay ASCII-clean.
$wsb = @"
<Configuration>
  <MappedFolders>
    <MappedFolder><HostFolder>$share</HostFolder><SandboxFolder>C:\share</SandboxFolder><ReadOnly>false</ReadOnly></MappedFolder>
  </MappedFolders>
  <LogonCommand><Command>cmd.exe /c C:\share\run.cmd</Command></LogonCommand>
</Configuration>
"@
[System.IO.File]::WriteAllText((Join-Path $share "run.wsb"), $wsb, (New-Object System.Text.UTF8Encoding($false)))

Get-Process -Name "WindowsSandbox*" -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Seconds 3
$sandbox = Start-Process "C:\Windows\System32\WindowsSandbox.exe" -ArgumentList "`"$(Join-Path $share 'run.wsb')`"" -PassThru
Write-Host "sandbox $($sandbox.Id); waiting up to $WaitSeconds s for $result"

$deadline = (Get-Date).AddSeconds($WaitSeconds)
while ((Get-Date) -lt $deadline) {
    Start-Sleep -Seconds 5
    if (Test-Path $localResult) {
        if ((Get-Content $localResult -Raw) -match "done") { break }
    }
}

if (-not $Keep) {
    Get-Process -Name "WindowsSandbox*" -ErrorAction SilentlyContinue | Stop-Process -Force
}

if (-not (Test-Path $localResult)) {
    Write-Host "no result came back. Windows Sandbox logon automation is unreliable; run again." -ForegroundColor Yellow
    Write-Host "share: $share"
    exit 2
}

Get-Content $localResult
if (Select-String -Path $localResult -Pattern "cli-exit 0" -Quiet) {
    Write-Host "clean machine: CLI started" -ForegroundColor Green
}
else {
    Write-Host "clean machine: CLI did not start (check the exit code above)" -ForegroundColor Red
    exit 1
}
