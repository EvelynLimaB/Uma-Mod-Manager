# Turns docs\ENTENDENDO_O_PROGRAMA.md into one plain-text speech script per chapter.
#
#   pwsh -File scripts/make-speech-scripts.ps1
#   pwsh -File scripts/make-speech-scripts.ps1 -Tags      # ElevenLabs v3 audio tags
#
# Why a script and not the markdown: a TTS engine reads `**`, backticks, em dashes
# and "|" out loud. The audio has to hear sentences, not formatting.
#
# Output: docs\audio\cap-NN.txt, UTF-8 without BOM, one chapter per file, so the
# course can be listened to in pieces and regenerated one chapter at a time
# (which is also how you keep the bill small).

param(
    [string]$Source = (Join-Path $PSScriptRoot "..\docs\ENTENDENDO_O_PROGRAMA.md"),
    [string]$OutDir = (Join-Path $PSScriptRoot "..\docs\audio"),
    [switch]$Tags
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $Source)) { throw "source not found: $Source" }
New-Item -ItemType Directory -Path $OutDir -Force | Out-Null

$markdown = [System.IO.File]::ReadAllText((Resolve-Path $Source), [System.Text.Encoding]::UTF8)
$lines = $markdown -split "`r?`n"

# Characters a voice should never have to pronounce.
$emDash   = [char]0x2014
$enDash   = [char]0x2013
$arrow    = [char]0x2192
$times    = [char]0x00D7
$lquote    = [char]0x2018
$rquote    = [char]0x2019
$ldquote   = [char]0x201C
$rdquote   = [char]0x201D

function Convert-ToSpeech {
    param([string[]]$Text)

    $out = New-Object System.Collections.Generic.List[string]
    $seenCharacter = $false

    foreach ($raw in $Text) {
        $line = $raw

        # Chapter and section headings: the chapter one is spoken as a title, the
        # section ones become a beat (a blank line) instead of being read.
        if ($line -match '^##\s+Cap\S+tulo\s+(\d+)\s*[\u2014-]\s*(.+)$') {
            if ($seenCharacter) { $out.Add("") }
            $out.Add(($Matches[2].Trim().TrimEnd('.') + "."))
            continue
        }
        if ($line -match '^#{1,6}\s') { $out.Add(""); continue }

        # Horizontal rules are chapter breaks, already represented by the title.
        if ($line -match '^\s*---\s*$') { $out.Add(""); continue }

        # Formatting that has no sound.
        $line = $line -replace '\*\*', ''
        $line = $line -replace '`', ''
        $line = $line -replace '^\s*[-*]\s+', ''

        # Punctuation and symbols, replaced by what a reader would say.
        $line = $line.Replace([string]$emDash, ",")
        $line = $line.Replace([string]$enDash, ",")
        $line = $line.Replace([string]$arrow, " vira ")
        $line = $line.Replace([string]$times, " vezes ")
        $line = $line.Replace([string]$lquote, "'")
        $line = $line.Replace([string]$rquote, "'")
        $line = $line.Replace([string]$ldquote, '"')
        $line = $line.Replace([string]$rdquote, '"')
        $line = $line -replace '\s+$', ''
        $line = $line -replace '\s{2,}', ' '

        if ($line -match '^Capitulo|^\d+\.\s') { $seenCharacter = $true }
        $out.Add($line)
    }

    # Collapse runs of blank lines: a paragraph break is one beat, not five.
    $clean = New-Object System.Collections.Generic.List[string]
    $blank = 0
    foreach ($l in $out) {
        if ($l -eq "") {
            $blank++
            if ($blank -le 1) { $clean.Add("") }
        }
        else {
            $blank = 0
            $clean.Add($l)
        }
    }
    return , $clean
}

# Split the document on chapter headings, keeping the front matter out.
$chapters = @()
$current = $null
for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($lines[$i] -match '^##\s+Cap\S+tulo\s+(\d+)') {
        if ($current) { $chapters += $current }
        $current = [pscustomobject]@{ Number = [int]$Matches[1]; Lines = New-Object System.Collections.Generic.List[string] }
    }
    if ($current) { $current.Lines.Add($lines[$i]) }
}
if ($current) { $chapters += $current }

if ($chapters.Count -eq 0) { throw "no chapters found in $Source" }

$report = @()
foreach ($chapter in $chapters) {
    $body = Convert-ToSpeech -Text $chapter.Lines.ToArray()
    $text = ($body -join "`n").Trim()

    if ($Tags) {
        # ElevenLabs v3 audio tags. Kept out of the plain script because other
        # engines would read them aloud.
        $text = "[warmly] " + $text
        $text = $text -replace "`n`n", "`n`n[pause]`n`n"
    }

    $name = "cap-{0:d2}.txt" -f $chapter.Number
    $path = Join-Path $OutDir $name
    [System.IO.File]::WriteAllText($path, $text + "`n", (New-Object System.Text.UTF8Encoding($false)))

    $report += [pscustomobject]@{
        File     = $name
        Words    = ($text -split '\s+' | Where-Object { $_ -ne '' }).Count
        Chars    = $text.Length
        Minutes  = [math]::Round((($text -split '\s+' | Where-Object { $_ -ne '' }).Count) / 150.0, 1)
    }
}

$report | Format-Table -AutoSize
""
"files:    {0}" -f $report.Count
"words:    {0}" -f (($report | Measure-Object Words -Sum).Sum)
"chars:    {0}  (this is what the TTS engine bills)" -f (($report | Measure-Object Chars -Sum).Sum)
"minutes:  {0}" -f [math]::Round((($report | Measure-Object Minutes -Sum).Sum), 0)
""
"Next: pick a chapter file, pick a voice, generate one, and judge it before generating all {0}." -f $report.Count
