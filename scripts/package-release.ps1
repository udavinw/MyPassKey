<#
.SYNOPSIS
    Packages MyPassKey Windows x64 Portable ZIP, Inno Setup Installer, SHA256SUMS.txt,
    docs/update.json, docs/RELEASE_NOTES_v<Version>.md, and docs/index.html.
.DESCRIPTION
    Used both by GitHub Actions (.github/workflows/release.yml) and for local releases.
    Requires `target/release/mypasskey.exe` and `target/release/mypasskey-native-host.exe`
    to already be compiled (`cargo build --release --bins`).
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,

    [Parameter(Mandatory = $true)]
    [int]$BuildNumber,

    [switch]$MarkRequired,

    [string]$RequiredReason = "",

    [string]$PreviousTag = "",

    [switch]$WindowsArtifactsOnly,

    [switch]$FinalizeRelease
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
function Read-Utf8([string]$Path) {
    return [System.IO.File]::ReadAllText($Path, $utf8NoBom)
}
function Write-Utf8NoBom([string]$Path, [string]$Content) {
    [System.IO.File]::WriteAllText($Path, $Content, $utf8NoBom)
}

$emDash = [char]0x2014
$copySign = [char]0x00A9
$rightArrow = [char]0x2192
$midDot = [char]0x00B7

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $repoRoot

$mainExe = Join-Path $repoRoot "target\release\mypasskey.exe"
$hostExe = Join-Path $repoRoot "target\release\mypasskey-native-host.exe"

$distDir = Join-Path $repoRoot "dist"
$portableName = "MyPassKey-v$Version-windows-x64"
$portableDir = Join-Path $distDir $portableName
$zipPath = Join-Path $distDir "$portableName.zip"
$setupPath = Join-Path $distDir "MyPassKey-Setup-$Version-x64.exe"
$macArmName = "MyPassKey-v$Version-macos-arm64.dmg"
$macArmPath = Join-Path $distDir $macArmName
$macX64Name = "MyPassKey-v$Version-macos-x64.dmg"
$macX64Path = Join-Path $distDir $macX64Name
$linuxTarName = "MyPassKey-v$Version-linux-x64.tar.gz"
$linuxTarPath = Join-Path $distDir $linuxTarName
$linuxDebName = "MyPassKey-$Version-amd64.deb"
$linuxDebPath = Join-Path $distDir $linuxDebName
$sumsPath = Join-Path $distDir "SHA256SUMS.txt"

if (-not $FinalizeRelease) {
if (-not (Test-Path $mainExe)) { throw "Missing release binary: $mainExe" }
if (-not (Test-Path $hostExe)) { throw "Missing native host binary: $hostExe" }

New-Item -ItemType Directory -Force -Path $portableDir | Out-Null

Copy-Item $mainExe (Join-Path $portableDir "MyPassKey.exe") -Force
Copy-Item $hostExe (Join-Path $portableDir "mypasskey-native-host.exe") -Force

$extDest = Join-Path $portableDir "browser-extension"
if (Test-Path $extDest) { Remove-Item $extDest -Recurse -Force }
Copy-Item (Join-Path $repoRoot "browser-extension") $extDest -Recurse -Force

$quickStartPath = Join-Path $portableDir "QUICK_START.txt"
$quickStartContent = @"
MyPassKey v$Version (Build $BuildNumber) $emDash Encrypted Password Manager (Windows x64)
=====================================================================
Copyright $copySign 2026 Developed by Udavin Wijesundara
Website: https://udavinwijesundara.com

GETTING STARTED
---------------
1. Run MyPassKey-Setup-$Version-x64.exe (or extract the portable ZIP anywhere).
2. Launch MyPassKey.exe $emDash zero runtime dependencies required.
3. On first launch:
   - Optionally choose a custom encrypted vault (.mpk) location or open an existing vault.
   - Enter and confirm a strong Master Password, then click "Create Vault".
   (Important: Your Master Password cannot be recovered if forgotten.)

QUICK CONTROLS & SHORTCUTS
--------------------------
- Ctrl + Shift + Space     : Summon global Quick-Search & Copy overlay from any app
- Double-click User Name   : Copy username / identifier to clipboard
- Double-click Password    : Copy password / secret (auto-clears after 30s)
- Double-click URL         : Open website in your selected browser
- Double-click Title/Notes : Open record details popup
- Ctrl + K                 : Focus global search across all records
- Ctrl + N                 : Add new item
- Ctrl + A / Ctrl+Click / Shift+Click : Multi-select items for bulk actions
- Ctrl + L                 : Lock vault immediately

BROWSER EXTENSION SETUP
-----------------------
- Keep mypasskey-native-host.exe next to MyPassKey.exe.
- Load the bundled browser-extension\ folder in Chrome, Edge, or Firefox (see browser-extension\README.md).
- Open MyPassKey $rightArrow Settings $rightArrow Browser extension and click "Register for Chrome, Edge & Firefox".

SECURITY SUMMARY
----------------
- Key Derivation : App-bound Argon2id (RFC 9106, 64 MiB, 3 iterations, 1 lane)
- Encryption     : AES-256-GCM AEAD with authenticated headers & fresh nonces
- Privacy        : Local-first encrypted storage, zero telemetry, automatic RAM & clipboard hygiene
- Updates        : Automatic HTTPS update checker with mandatory security build gate (Settings $rightArrow Updates)
"@
Write-Utf8NoBom $quickStartPath $quickStartContent

if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
Compress-Archive -Path $portableDir -DestinationPath $zipPath -CompressionLevel Optimal

# Locate Inno Setup 6 compiler
$isccCandidates = @(
    (Get-Command "ISCC.exe" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
    (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
    "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
    "C:\Program Files\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) }

$iscc = $isccCandidates | Select-Object -First 1
if (-not $iscc) {
    throw "Inno Setup 6 (ISCC.exe) not found. Install Inno Setup 6 before running package-release.ps1."
}

$isccOk = $false
for ($attempt = 1; $attempt -le 3; $attempt++) {
    & $iscc "/DMyAppVersion=$Version" (Join-Path $repoRoot "installer\MyPassKey.iss")
    if ($LASTEXITCODE -eq 0 -and (Test-Path $setupPath)) {
        $isccOk = $true
        break
    }
    if ($attempt -lt 3) {
        Write-Warning "ISCC.exe attempt $attempt failed (exit $LASTEXITCODE); retrying in 2s (transient AV lock)..."
        Start-Sleep -Seconds 2
    }
}
if (-not $isccOk) {
    throw "ISCC.exe failed after 3 attempts (last exit code $LASTEXITCODE)"
}
} # end if (-not $FinalizeRelease)

function Get-LowerSha256([string]$Path) {
    return (Get-FileHash -Path $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

if (-not (Test-Path $setupPath)) { throw "Missing Windows installer: $setupPath" }
if (-not (Test-Path $zipPath)) { throw "Missing Windows portable ZIP: $zipPath" }

$setupHash = Get-LowerSha256 $setupPath
$zipHash = Get-LowerSha256 $zipPath
$exePathInPortable = Join-Path $portableDir "MyPassKey.exe"
$hostPathInPortable = Join-Path $portableDir "mypasskey-native-host.exe"
$exeHash = if (Test-Path $exePathInPortable) { Get-LowerSha256 $exePathInPortable } else { "" }
$hostHash = if (Test-Path $hostPathInPortable) { Get-LowerSha256 $hostPathInPortable } else { "" }
$macArmHash = if (Test-Path $macArmPath) { Get-LowerSha256 $macArmPath } else { "" }
$macX64Hash = if (Test-Path $macX64Path) { Get-LowerSha256 $macX64Path } else { "" }
$linuxTarHash = if (Test-Path $linuxTarPath) { Get-LowerSha256 $linuxTarPath } else { "" }
$linuxDebHash = if (Test-Path $linuxDebPath) { Get-LowerSha256 $linuxDebPath } else { "" }

$setupMb = "{0:N2}" -f ((Get-Item $setupPath).Length / 1MB)
$zipMb = "{0:N2}" -f ((Get-Item $zipPath).Length / 1MB)
$setupApproxMb = "{0:N1}" -f ((Get-Item $setupPath).Length / 1MB)
$macArmMb = if (Test-Path $macArmPath) { "{0:N2}" -f ((Get-Item $macArmPath).Length / 1MB) } else { "" }
$macX64Mb = if (Test-Path $macX64Path) { "{0:N2}" -f ((Get-Item $macX64Path).Length / 1MB) } else { "" }
$linuxTarMb = if (Test-Path $linuxTarPath) { "{0:N2}" -f ((Get-Item $linuxTarPath).Length / 1MB) } else { "" }
$linuxDebMb = if (Test-Path $linuxDebPath) { "{0:N2}" -f ((Get-Item $linuxDebPath).Length / 1MB) } else { "" }

$sumLines = @(
    "$setupHash  MyPassKey-Setup-$Version-x64.exe",
    "$zipHash  $portableName.zip"
)
if ($exeHash) { $sumLines += "$exeHash  $portableName/MyPassKey.exe" }
if ($hostHash) { $sumLines += "$hostHash  $portableName/mypasskey-native-host.exe" }
if ($macArmHash) { $sumLines += "$macArmHash  $macArmName" }
if ($macX64Hash) { $sumLines += "$macX64Hash  $macX64Name" }
if ($linuxTarHash) { $sumLines += "$linuxTarHash  $linuxTarName" }
if ($linuxDebHash) { $sumLines += "$linuxDebHash  $linuxDebName" }
Set-Content -Path $sumsPath -Value $sumLines -Encoding ASCII

if ($WindowsArtifactsOnly) {
    Write-Host "Packaged Windows artifacts for MyPassKey v$Version (Build $BuildNumber)."
    Write-Host "  Installer : $setupPath ($setupMb MB)  SHA-256=$setupHash"
    Write-Host "  Portable  : $zipPath ($zipMb MB)  SHA-256=$zipHash"
    $global:LASTEXITCODE = 0
    exit 0
}

# Gather recent commit highlights (fallback when creating a new auto-bumped release)
$commitHighlights = @()
try {
    $range = if ($PreviousTag) { "$PreviousTag..HEAD" } else { "-n 8" }
    $logArgs = if ($PreviousTag) { @("log", $range, "--pretty=format:%s") } else { @("log", "-n", "8", "--pretty=format:%s") }
    $rawLogs = & git @logArgs 2>$null
    if ($LASTEXITCODE -eq 0) {
        foreach ($line in $rawLogs) {
            $t = $line.Trim()
            if ($t -and -not $t.StartsWith("chore(release):")) {
                $commitHighlights += $t
            }
        }
    }
    $global:LASTEXITCODE = 0
} catch {
    $commitHighlights = @()
}

# Read existing docs/update.json to preserve min_required floor when not raising it
$updateJsonPath = Join-Path $repoRoot "docs\update.json"
$existingUpdate = $null
if (Test-Path $updateJsonPath) {
    try {
        $existingUpdate = (Read-Utf8 $updateJsonPath) | ConvertFrom-Json
    } catch {
        $existingUpdate = $null
    }
}

$minReqVersion = if ($MarkRequired) {
    $Version
} elseif ($existingUpdate -and $existingUpdate.min_required_version) {
    [string]$existingUpdate.min_required_version
} else {
    $Version
}

$minReqBuild = if ($MarkRequired) {
    $BuildNumber
} elseif ($existingUpdate -and $existingUpdate.min_required_build) {
    [int]$existingUpdate.min_required_build
} else {
    $BuildNumber
}

$effectiveReason = if ($RequiredReason.Trim().Length -gt 0) {
    $RequiredReason.Trim()
} elseif ($MarkRequired) {
    "MyPassKey v$Version (Build $BuildNumber) includes a critical security or stability fix. Please update to continue using MyPassKey."
} elseif ($existingUpdate -and $existingUpdate.required_reason) {
    [string]$existingUpdate.required_reason
} else {
    "Please update to the minimum required MyPassKey release to continue."
}

$highlights = if ($existingUpdate -and $existingUpdate.latest_version -eq $Version -and $existingUpdate.highlights -and $existingUpdate.highlights.Count -gt 0) {
    @($existingUpdate.highlights)
} elseif ($commitHighlights.Count -gt 0) {
    @($commitHighlights | Select-Object -First 6)
} else {
    @("MyPassKey v$Version (Build $BuildNumber) release")
}

$releaseDate = (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd")
$releaseNotesUrl = "https://github.com/udavinw/MyPassKey/releases/tag/v$Version"
$downloadUrl = "https://github.com/udavinw/MyPassKey/releases/download/v$Version/MyPassKey-Setup-$Version-x64.exe"
$portableUrl = "https://github.com/udavinw/MyPassKey/releases/download/v$Version/$portableName.zip"
$macArmUrl = "https://github.com/udavinw/MyPassKey/releases/download/v$Version/$macArmName"
$macX64Url = "https://github.com/udavinw/MyPassKey/releases/download/v$Version/$macX64Name"
$linuxTarUrl = "https://github.com/udavinw/MyPassKey/releases/download/v$Version/$linuxTarName"

$updateObj = [ordered]@{
    schema_version       = 1
    latest_version       = $Version
    latest_build         = $BuildNumber
    min_required_version = $minReqVersion
    min_required_build   = $minReqBuild
    required_reason      = $effectiveReason
    release_date         = $releaseDate
    release_notes_url    = $releaseNotesUrl
    download_url         = $downloadUrl
    portable_url         = $portableUrl
    macos_arm64_url      = $macArmUrl
    macos_x64_url        = $macX64Url
    linux_x64_url        = $linuxTarUrl
    installer_sha256     = $setupHash
    highlights           = $highlights
}
Write-Utf8NoBom $updateJsonPath (($updateObj | ConvertTo-Json -Depth 4) + "`n")

# Update or generate docs/RELEASE_NOTES_v<Version>.md
$notesPath = Join-Path $repoRoot "docs\RELEASE_NOTES_v$Version.md"
$sumBlockBody = $sumLines -join "`r`n"
$checksumBlock = @"
``````text
$sumBlockBody
``````
"@

if (Test-Path $notesPath) {
    $notesText = Read-Utf8 $notesPath
    $notesText = [regex]::Replace($notesText, '```text[\s\S]*?```', $checksumBlock, 1)
    $notesText = [regex]::Replace($notesText, 'MyPassKey-Setup-' + [regex]::Escape($Version) + '-x64\.exe`\s*\(`[^`]+`\)', "MyPassKey-Setup-$Version-x64.exe`` (``$setupMb MB``)")
    $notesText = [regex]::Replace($notesText, [regex]::Escape($portableName) + '\.zip`\s*\(`[^`]+`\)', "$portableName.zip`` (``$zipMb MB``)")
    if ($macArmMb) { $notesText = [regex]::Replace($notesText, [regex]::Escape($macArmName) + '`\s*\(`[^`]+`\)', "$macArmName`` (``$macArmMb MB``)") }
    if ($macX64Mb) { $notesText = [regex]::Replace($notesText, [regex]::Escape($macX64Name) + '`\s*\(`[^`]+`\)', "$macX64Name`` (``$macX64Mb MB``)") }
    if ($linuxTarMb) { $notesText = [regex]::Replace($notesText, [regex]::Escape($linuxTarName) + '`\s*\(`[^`]+`\)', "$linuxTarName`` (``$linuxTarMb MB``)") }
    if ($linuxDebMb) { $notesText = [regex]::Replace($notesText, [regex]::Escape($linuxDebName) + '`\s*\(`[^`]+`\)', "$linuxDebName`` (``$linuxDebMb MB``)") }
    Write-Utf8NoBom $notesPath $notesText
} else {
    $bulletLines = ($highlights | ForEach-Object { "- $_" }) -join "`r`n"
    $dlLines = @(
        "- **Windows Setup Installer (Recommended)**: ``MyPassKey-Setup-$Version-x64.exe`` (``$setupMb MB``)",
        "- **Windows Portable Edition (No Install)**: ``$portableName.zip`` (``$zipMb MB``)"
    )
    if ($macArmMb) { $dlLines += "- **macOS Apple Silicon (M1–M4)**: ``$macArmName`` (``$macArmMb MB``)" }
    if ($macX64Mb) { $dlLines += "- **macOS Intel (x64)**: ``$macX64Name`` (``$macX64Mb MB``)" }
    if ($linuxDebMb) { $dlLines += "- **Linux Debian / Ubuntu (`.deb`)**: ``$linuxDebName`` (``$linuxDebMb MB``)" }
    if ($linuxTarMb) { $dlLines += "- **Linux Portable (`.tar.gz`)**: ``$linuxTarName`` (``$linuxTarMb MB``)" }
    $dlBlock = $dlLines -join "`r`n"

    $newNotes = @"
<!-- build-number: $BuildNumber -->
<!-- min-required-version: $minReqVersion -->
<!-- min-required-build: $minReqBuild -->
<!-- required-reason: $effectiveReason -->

# MyPassKey v$Version (Build $BuildNumber) $emDash Windows, macOS & Linux Release

## Downloads
$dlBlock

## Highlights
$bulletLines

## SHA-256 Checksums
$checksumBlock

Verify checksums:
- **Windows (PowerShell):** ``Get-FileHash .\MyPassKey-Setup-$Version-x64.exe -Algorithm SHA256``
- **macOS:** ``shasum -a 256 $macArmName``
- **Linux:** ``sha256sum $linuxTarName``

---
Copyright $copySign 2026 Developed by **Udavin Wijesundara** $emDash [udavinwijesundara.com](https://udavinwijesundara.com)
"@
    Write-Utf8NoBom $notesPath ($newNotes + "`n")
}

# Sync docs/index.html links, version labels, sizes, and SHA-256 hashes
$indexPath = Join-Path $repoRoot "docs\index.html"
if (Test-Path $indexPath) {
    $html = Read-Utf8 $indexPath
    $shortVer = ($Version -split '\.')[0..1] -join '.'

    $html = [regex]::Replace($html, 'MyPassKey v\d+\.\d+\.\d+', "MyPassKey v$Version")
    $html = [regex]::Replace($html, '<span class="version-pill">v\d+\.\d+\.\d+</span>', "<span class=`"version-pill`">v$Version</span>")
    $html = [regex]::Replace($html, 'Download v\d+\.\d+', "Download v$shortVer")
    $html = [regex]::Replace($html, 'Public Release v\d+\.\d+\.\d+', "Public Release v$Version")
    $html = [regex]::Replace($html, "Release v\d+\.\d+\.\d+ (&middot;|$midDot) Build \d+", "Release v$Version &middot; Build $BuildNumber")
    $html = [regex]::Replace($html, 'Release v\d+\.\d+\.\d+</a>', "Release v$Version</a>")
    $html = [regex]::Replace($html, 'releases/tag/v\d+\.\d+\.\d+', "releases/tag/v$Version")
    $html = [regex]::Replace($html, 'releases/download/v\d+\.\d+\.\d+/MyPassKey-Setup-\d+\.\d+\.\d+-x64\.exe', "releases/download/v$Version/MyPassKey-Setup-$Version-x64.exe")
    $html = [regex]::Replace($html, 'releases/download/v\d+\.\d+\.\d+/MyPassKey-v\d+\.\d+\.\d+-windows-x64\.zip', "releases/download/v$Version/$portableName.zip")
    $html = [regex]::Replace($html, 'releases/download/v\d+\.\d+\.\d+/MyPassKey-v\d+\.\d+\.\d+-macos-arm64\.dmg', "releases/download/v$Version/$macArmName")
    $html = [regex]::Replace($html, 'releases/download/v\d+\.\d+\.\d+/MyPassKey-v\d+\.\d+\.\d+-macos-x64\.dmg', "releases/download/v$Version/$macX64Name")
    $html = [regex]::Replace($html, 'releases/download/v\d+\.\d+\.\d+/MyPassKey-v\d+\.\d+\.\d+-linux-x64\.tar\.gz', "releases/download/v$Version/$linuxTarName")
    $html = [regex]::Replace($html, 'releases/download/v\d+\.\d+\.\d+/MyPassKey-\d+\.\d+\.\d+-amd64\.deb', "releases/download/v$Version/$linuxDebName")
    $html = [regex]::Replace($html, 'releases/download/v\d+\.\d+\.\d+/SHA256SUMS\.txt', "releases/download/v$Version/SHA256SUMS.txt")
    $html = [regex]::Replace($html, 'MyPassKey-Setup-\d+\.\d+\.\d+-x64\.exe', "MyPassKey-Setup-$Version-x64.exe")
    $html = [regex]::Replace($html, 'MyPassKey-v\d+\.\d+\.\d+-windows-x64\.zip', "$portableName.zip")
    $html = [regex]::Replace($html, 'MyPassKey-v\d+\.\d+\.\d+-macos-arm64\.dmg', $macArmName)
    $html = [regex]::Replace($html, 'MyPassKey-v\d+\.\d+\.\d+-macos-x64\.dmg', $macX64Name)
    $html = [regex]::Replace($html, 'MyPassKey-v\d+\.\d+\.\d+-linux-x64\.tar\.gz', $linuxTarName)
    $html = [regex]::Replace($html, 'MyPassKey-\d+\.\d+\.\d+-amd64\.deb', $linuxDebName)
    $html = [regex]::Replace($html, '<span id="meta-size">[^<]+</span>', "<span id=`"meta-size`">~$setupApproxMb MB Installer</span>")
    $html = [regex]::Replace($html, '<span id="setup-size">[^<]+</span>', "<span id=`"setup-size`">$setupMb MB</span>")
    $html = [regex]::Replace($html, '<span id="zip-size">[^<]+</span>', "<span id=`"zip-size`">$zipMb MB</span>")
    if ($macArmMb) { $html = [regex]::Replace($html, '<span id="macos-arm64-size">[^<]+</span>', "<span id=`"macos-arm64-size`">$macArmMb MB</span>") }
    if ($macX64Mb) { $html = [regex]::Replace($html, '<span id="macos-x64-size">[^<]+</span>', "<span id=`"macos-x64-size`">$macX64Mb MB</span>") }
    if ($linuxDebMb) { $html = [regex]::Replace($html, '<span id="linux-deb-size">[^<]+</span>', "<span id=`"linux-deb-size`">$linuxDebMb MB</span>") }
    if ($linuxTarMb) { $html = [regex]::Replace($html, '<span id="linux-tar-size">[^<]+</span>', "<span id=`"linux-tar-size`">$linuxTarMb MB</span>") }
    $html = [regex]::Replace($html, '<span class="mono hash-val" id="hash-setup" title="SHA-256">SHA-256: [0-9a-f]{64}</span>\s*<button class="copy-btn" type="button" data-copy="[0-9a-f]{64}">Copy</button>', "<span class=`"mono hash-val`" id=`"hash-setup`" title=`"SHA-256`">SHA-256: $setupHash</span>`r`n                  <button class=`"copy-btn`" type=`"button`" data-copy=`"$setupHash`">Copy</button>")
    $html = [regex]::Replace($html, '<span class="mono hash-val" id="hash-zip" title="SHA-256">SHA-256: [0-9a-f]{64}</span>\s*<button class="copy-btn" type="button" data-copy="[0-9a-f]{64}">Copy</button>', "<span class=`"mono hash-val`" id=`"hash-zip`" title=`"SHA-256`">SHA-256: $zipHash</span>`r`n                  <button class=`"copy-btn`" type=`"button`" data-copy=`"$zipHash`">Copy</button>")
    if ($macArmHash) { $html = [regex]::Replace($html, '<span class="mono hash-val" id="hash-macos-arm64" title="[^"]*">SHA-256: [^<]+</span>\s*<button class="copy-btn" type="button" data-copy="[^"]*">Copy</button>', "<span class=`"mono hash-val`" id=`"hash-macos-arm64`" title=`"SHA-256 (Apple Silicon)`">SHA-256: $macArmHash</span>`r`n                  <button class=`"copy-btn`" type=`"button`" data-copy=`"$macArmHash`">Copy</button>") }
    if ($linuxTarHash) { $html = [regex]::Replace($html, '<span class="mono hash-val" id="hash-linux" title="[^"]*">SHA-256: [^<]+</span>\s*<button class="copy-btn" type="button" data-copy="[^"]*">Copy</button>', "<span class=`"mono hash-val`" id=`"hash-linux`" title=`"SHA-256 (tar.gz)`">SHA-256: $linuxTarHash</span>`r`n                  <button class=`"copy-btn`" type=`"button`" data-copy=`"$linuxTarHash`">Copy</button>") }

    Write-Utf8NoBom $indexPath $html
}

Write-Host "Packaged MyPassKey v$Version (Build $BuildNumber) successfully."
Write-Host "  Installer : $setupPath ($setupMb MB)  SHA-256=$setupHash"
Write-Host "  Portable  : $zipPath ($zipMb MB)  SHA-256=$zipHash"
$global:LASTEXITCODE = 0
