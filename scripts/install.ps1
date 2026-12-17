# Courvee Notes installer for Windows - downloads the latest binary release from GitHub
$ErrorActionPreference = "Stop"

$Repo = "Kodjaoglanian/courvee-notes"
$InstallDir = "$env:LOCALAPPDATA\Courvee"
$BinaryName = "courvee-notes.exe"

Write-Host ""
Write-Host "  Courvee Notes — Local-first AI Memory, Hybrid Search & Encrypted Vault"
Write-Host ""

$Arch = if ([Environment]::Is64BitOperatingSystem) { "x64" } else { "x86" }

$AssetName = "courvee-notes-windows-$Arch.exe"
$BaseUrl = "https://github.com/$Repo/releases/latest/download"
$DownloadUrl = "$BaseUrl/$AssetName"
$SumsUrl = "$BaseUrl/SHA256SUMS"

if (!(Test-Path $InstallDir)) {
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
}

$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) ([System.IO.Path]::GetRandomFileName())
New-Item -ItemType Directory -Path $TempDir -Force | Out-Null

try {
    $TempBinary = Join-Path $TempDir $AssetName
    $TempSums = Join-Path $TempDir "SHA256SUMS"

    Write-Host "  Downloading Courvee for windows/$Arch..."
    Invoke-WebRequest -Uri $DownloadUrl -OutFile $TempBinary
    Invoke-WebRequest -Uri $SumsUrl -OutFile $TempSums

    Write-Host "  Verifying SHA-256 checksum..."
    $Expected = $null
    foreach ($Line in Get-Content $TempSums) {
        if ($Line -match '^([a-fA-F0-9]{64})\s+\*?(.+)$') {
            $Name = $Matches[2].Trim()
            if ($Name -eq $AssetName) {
                $Expected = $Matches[1].ToLowerInvariant()
                break
            }
        }
    }

    if (!$Expected) {
        throw "SHA256SUMS does not contain an entry for $AssetName; refusing to install an unverified binary."
    }

    $Actual = (Get-FileHash -Path $TempBinary -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($Actual -ne $Expected) {
        throw "Checksum mismatch for $AssetName. Expected $Expected, got $Actual. The downloaded file was not installed."
    }

    $DestPath = Join-Path $InstallDir $BinaryName
    Move-Item -Path $TempBinary -Destination $DestPath -Force
} finally {
    if (Test-Path $TempDir) {
        Remove-Item -Path $TempDir -Recurse -Force
    }
}

Write-Host ""
Write-Host "  Installed to: $DestPath"
Write-Host ""

$Path = [Environment]::GetEnvironmentVariable("PATH", "User")
if ($Path -notlike "*$InstallDir*") {
    Write-Host "  Adding $InstallDir to your PATH..."
    [Environment]::SetEnvironmentVariable("PATH", "$Path;$InstallDir", "User")
    Write-Host "  PATH updated. Restart your terminal for changes to take effect."
} else {
    Write-Host "  Courvee Notes is ready. Run: courvee-notes --vault C:\path\to\your\notes"
}

Write-Host ""
Write-Host "  To update later, run: courvee-notes update"
Write-Host ""
