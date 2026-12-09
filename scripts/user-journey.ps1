# A user's journey, asserted. Runs the whole path a first-time user takes, from
# an empty manager folder to a deleted mod, and fails on the first step that does
# not behave.
#
# It talks to the game folder (detection) and downloads from the catalogue, so it
# is an integration check, not a unit test.
#
#   pwsh -File scripts/user-journey.ps1
#   pwsh -File scripts/user-journey.ps1 -ModId 638345 -Keep
#   pwsh -File scripts/user-journey.ps1 -Binary <path-to-umml.exe>
#
# On a machine whose security policy refuses unsigned binaries copied outside
# their build folder, build straight into a writable folder and pass -Binary:
#   cargo build --release --bin umml --target-dir <dir>
#   pwsh -File scripts/user-journey.ps1 -Binary <dir>\release\umml.exe
#
# Exit code 0 means every step held. Anything else names the step that failed.

param(
    [int]$ModId = 638345,
    [string]$Root = (Join-Path $env:TEMP "umml-journey"),
    [string]$Binary = (Join-Path $PSScriptRoot "..\rust\target\release\umml.exe"),
    [switch]$Keep
)

$ErrorActionPreference = "Stop"
$script:failed = 0
$script:steps = @()

function Step([string]$name, [scriptblock]$body) {
    try {
        $detail = & $body
        $script:steps += [pscustomobject]@{ step = $name; ok = $true; detail = $detail }
        Write-Host ("PASS  {0,-28} {1}" -f $name, $detail) -ForegroundColor Green
    }
    catch {
        $script:failed++
        $script:steps += [pscustomobject]@{ step = $name; ok = $false; detail = $_.Exception.Message }
        Write-Host ("FAIL  {0,-28} {1}" -f $name, $_.Exception.Message) -ForegroundColor Red
    }
}

function Assert([bool]$condition, [string]$message) {
    if (-not $condition) { throw $message }
}

# PowerShell 5.1 turns an empty JSON array into $null, and @($null).Count is 1,
# while a single PSCustomObject has no usable .Count at all. The comma forces an
# array so "one row", "no rows" and "many rows" all count correctly.
function Items($value) {
    return ,@($value | Where-Object { $null -ne $_ })
}

function Run([string[]]$arguments) {
    $output = & $Binary @arguments 2>&1
    $code = $LASTEXITCODE
    return [pscustomobject]@{ code = $code; text = ($output -join "`n") }
}

if (-not (Test-Path $Binary)) {
    Write-Host "binary not found: $Binary" -ForegroundColor Red
    exit 2
}

if (Test-Path $Root) { Remove-Item -Recurse -Force $Root }
New-Item -ItemType Directory -Path $Root -Force | Out-Null

Step "start empty" {
    Assert (-not (Test-Path (Join-Path $Root "settings.json"))) "a fresh folder must have no settings"
    "no settings, no library"
}

Step "detect the game" {
    $result = Run @("detect", "--manager", $Root)
    Assert ($result.code -eq 0) "detect failed: $($result.text)"
    Assert ($result.text -match "found .*UmamusumePrettyDerby") "detect did not report an install: $($result.text)"
    $settings = Get-Content (Join-Path $Root "settings.json") -Raw | ConvertFrom-Json
    Assert ([bool]$settings.dat_path) "dat_path was not recorded"
    Assert (Test-Path $settings.dat_path) "recorded dat_path does not exist: $($settings.dat_path)"
    "dat=$($settings.dat_path)"
}

Step "install from the catalogue" {
    $result = Run @("install", "$ModId", "--manager", $Root)
    Assert ($result.code -eq 0) "install failed: $($result.text)"
    Assert ($result.text -match "(\d+) target\(s\)") "install did not report targets: $($result.text)"
    $targets = [int]$Matches[1]
    Assert ($targets -gt 0) "install produced no target"
    $registry = Get-Content (Join-Path $Root "mods.json") -Raw | ConvertFrom-Json
    Assert ((Items $registry.mods).Count -ge 1) "the mod was not registered"
    $profiles = Get-Content (Join-Path $Root "profiles.json") -Raw | ConvertFrom-Json
    $enabled = Items $profiles.profiles[0].enabled
    Assert ($enabled.Count -eq 1) "a freshly installed mod must be enabled exactly once, got $($enabled.Count)"
    "$targets target(s), enabled"
}

Step "plan installs it" {
    $result = Run @("plan", "--manager", $Root, "--profile", "Default", "--json")
    Assert ($result.code -eq 0) "plan failed: $($result.text)"
    $plan = $result.text | ConvertFrom-Json
    $blockers = Items $plan.blockers
    $claims = Items $plan.claims
    Assert ($blockers.Count -eq 0) "unexpected blockers: $($blockers -join '; ')"
    Assert ($claims.Count -gt 0) "no claims for an enabled mod"
    "$($claims.Count) claim(s), 0 blocker(s)"
}

Step "disable removes it from the plan" {
    $profiles = Get-Content (Join-Path $Root "profiles.json") -Raw | ConvertFrom-Json
    $id = (Items $profiles.profiles[0].enabled)[0]
    Assert ([bool]$id) "no enabled mod to disable"
    $result = Run @("disable", $id, "--manager", $Root)
    Assert ($result.code -eq 0) "disable failed: $($result.text)"
    $plan = (Run @("plan", "--manager", $Root, "--profile", "Default", "--json")).text | ConvertFrom-Json
    Assert ((Items $plan.claims).Count -eq 0) "a disabled mod still has claims"
    $result = Run @("enable", $id, "--manager", $Root)
    Assert ($result.code -eq 0) "enable failed: $($result.text)"
    "off and on again"
}

Step "delete frees the files" {
    $profiles = Get-Content (Join-Path $Root "profiles.json") -Raw | ConvertFrom-Json
    $id = (Items $profiles.profiles[0].enabled)[0]
    Assert ([bool]$id) "no enabled mod to delete"
    $sources = Join-Path $Root "sources\$id"
    $prepared = Join-Path $Root "prepared\$id"
    $result = Run @("delete", $id, "--manager", $Root)
    Assert ($result.code -eq 0) "delete failed: $($result.text)"
    Assert (-not (Test-Path $sources)) "sources still exist: $sources"
    Assert (-not (Test-Path $prepared)) "prepared still exist: $prepared"
    $registry = Get-Content (Join-Path $Root "mods.json") -Raw | ConvertFrom-Json
    Assert ((Items $registry.mods).Count -eq 0) "the registry still lists the mod"
    $profiles = Get-Content (Join-Path $Root "profiles.json") -Raw | ConvertFrom-Json
    Assert ((Items $profiles.profiles[0].enabled).Count -eq 0) "the profile still enables a deleted mod"
    $result.text.Trim()
}

Step "usage sees no orphans" {
    $result = Run @("usage", "--manager", $Root, "--json")
    Assert ($result.code -eq 0) "usage failed: $($result.text)"
    $payload = $result.text | ConvertFrom-Json
    $rows = Items $payload.mods
    $orphans = Items ($rows | Where-Object { -not $_.registered })
    Assert ($orphans.Count -eq 0) "orphans survived a delete: $(($orphans | ForEach-Object { $_.id }) -join ', ')"
    # The archive was transport, not library: nothing may be left in the cache.
    Assert ([int]$payload.cache_bytes -eq 0) "download cache still holds $($payload.cache_bytes) byte(s)"
    "0 orphan(s), cache empty"
}

if (-not $Keep) { Remove-Item -Recurse -Force $Root -ErrorAction SilentlyContinue }

Write-Host ""
if ($script:failed -eq 0) {
    Write-Host "journey passed: $($script:steps.Count) step(s)" -ForegroundColor Green
    exit 0
}
Write-Host ("journey failed: {0} of {1} step(s)" -f $script:failed, $script:steps.Count) -ForegroundColor Red
exit 1
